//! Administration : comptes, invitations, réglages, entretien, étiquetage des packs et constructeurs.

use crate::auth::{self, random_token, User};
use crate::db::{self, now};
use crate::error::{bad, forbidden, not_found, AppError, Res};
use crate::policy::{self, audit, Origin, Settings};
use crate::samples::{attachment, serve};
use crate::search::Sql;
use crate::{covers, meta, packs, scan, Shared};
use axum::body::Bytes;
use axum::extract::{FromRequestParts, Path, Query, Request, State};
use axum::http::{header, request::Parts, Extensions, HeaderMap};
use axum::response::Response;
use axum::Json;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::Path as FsPath;

pub struct Admin(pub User);

impl FromRequestParts<Shared> for Admin {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self, Self::Rejection> {
        let user = User::from_request_parts(parts, app).await?;
        if user.is_admin {
            Ok(Admin(user))
        } else {
            Err(forbidden())
        }
    }
}

fn note(app: &Shared, admin: &User, origin: &Origin, action: &str, detail: &str) {
    audit(app, Some((admin.id, &admin.username)), action, detail, &origin.address());
}

/* ---------- comptes ---------- */

pub async fn users(State(app): State<Shared>, Admin(me): Admin) -> Res<Json<Value>> {
    let c = app.db.lock().unwrap();
    let used: HashMap<i64, i64> = c
        .prepare(
            "SELECT IFNULL(s.added_by,p.owner_id) AS who, SUM(s.size) FROM samples s JOIN packs p ON p.id=s.pack_id
             WHERE (s.root='up' OR s.added_by IS NOT NULL) AND IFNULL(s.added_by,p.owner_id) IS NOT NULL GROUP BY who",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let rows: Vec<Value> = c
        .prepare(
            "SELECT u.id,u.username,u.is_admin,u.role,u.disabled,u.pending,u.created_at,u.last_seen,u.quota_mb,
                    u.grants,u.denies,u.note,
                    (SELECT COUNT(*) FROM packs p WHERE p.owner_id=u.id),
                    (SELECT COUNT(*) FROM sessions s WHERE s.user_id=u.id AND s.expires>?1)
             FROM users u ORDER BY u.pending DESC, u.username COLLATE NOCASE",
        )?
        .query_map([now()], |r| {
            let id: i64 = r.get(0)?;
            let admin: bool = r.get(2)?;
            let role: String = r.get(3)?;
            let (grants, denies): (String, String) = (r.get(9)?, r.get(10)?);
            let split = |s: &str| s.split_whitespace().map(str::to_string).collect::<Vec<_>>();
            Ok(json!({
                "id": id, "username": r.get::<_, String>(1)?,
                "role": if admin { "admin" } else if policy::is_role(&role) { &role } else { "member" },
                "disabled": r.get::<_, bool>(4)?, "pending": r.get::<_, bool>(5)?,
                "created_at": r.get::<_, i64>(6)?, "last_seen": r.get::<_, i64>(7)?,
                "quota_mb": r.get::<_, i64>(8)?, "grants": split(&grants), "denies": split(&denies),
                "note": r.get::<_, String>(11)?, "packs": r.get::<_, i64>(12)?, "sessions": r.get::<_, i64>(13)?,
                "used": used.get(&id).copied().unwrap_or(0),
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(json!({ "users": rows, "me": me.id })))
}

/// Rôle stocké : le drapeau administrateur et le rôle des autres comptes.
fn role_columns(role: &str) -> Res<(bool, &str)> {
    match role {
        "admin" => Ok((true, "")),
        r if policy::is_role(r) => Ok((false, r)),
        _ => Err(bad("Rôle inconnu")),
    }
}

#[derive(Deserialize)]
pub struct NewUser {
    username: String,
    password: String,
    role: String,
}

pub async fn add_user(State(app): State<Shared>, Admin(me): Admin, origin: Origin, Json(b): Json<NewUser>) -> Res<Json<Value>> {
    let name = auth::check_name(&b.username)?;
    auth::check_password(&app, &b.password)?;
    let (admin, role) = role_columns(&b.role)?;
    let hash = auth::hash_password(b.password).await?;
    let id = {
        let c = app.db.lock().unwrap();
        let inserted = c.execute(
            "INSERT OR IGNORE INTO users(username,pass_hash,is_admin,created_at,role) VALUES(?1,?2,?3,?4,?5)",
            params![name, hash, admin, now(), role],
        )?;
        if inserted == 0 {
            return Err(bad("Ce pseudo est déjà pris"));
        }
        c.last_insert_rowid()
    };
    note(&app, &me, &origin, "user_add", &format!("{name} ({})", b.role));
    Ok(Json(json!({ "id": id })))
}

#[derive(Deserialize)]
pub struct UserChange {
    role: Option<String>,
    disabled: Option<bool>,
    approve: Option<bool>,
    password: Option<String>,
    quota_mb: Option<i64>,
    grants: Option<Vec<String>>,
    denies: Option<Vec<String>>,
    note: Option<String>,
}

fn name_of(c: &Connection, id: i64) -> Res<(String, bool)> {
    c.query_row("SELECT username,is_admin FROM users WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(not_found)
}

fn known_perms(list: &[String]) -> String {
    list.iter().map(String::as_str).filter(|p| policy::PERMS.iter().any(|k| k.0 == *p)).collect::<Vec<_>>().join(" ")
}

pub async fn edit_user(
    State(app): State<Shared>,
    Admin(me): Admin,
    origin: Origin,
    Path(id): Path<i64>,
    Json(b): Json<UserChange>,
) -> Res<Json<()>> {
    let role = b.role.as_deref().map(role_columns).transpose()?;
    // Un administrateur ne peut pas se retirer ses droits : il en reste toujours un.
    if id == me.id && (role.is_some_and(|r| !r.0) || b.disabled == Some(true)) {
        return Err(bad("Impossible sur ton propre compte : demande à un autre administrateur"));
    }
    let hash = match b.password {
        Some(p) => {
            auth::check_password(&app, &p)?;
            Some(auth::hash_password(p).await?)
        }
        None => None,
    };
    let name = {
        let mut db = app.db.lock().unwrap();
        let c = db.transaction()?;
        let (name, _) = name_of(&c, id)?;
        if let Some((admin, role)) = role {
            c.execute("UPDATE users SET is_admin=?2, role=?3 WHERE id=?1", params![id, admin, role])?;
        }
        if let Some(v) = b.disabled {
            c.execute("UPDATE users SET disabled=?2 WHERE id=?1", params![id, v])?;
        }
        if b.approve == Some(true) {
            c.execute("UPDATE users SET pending=0 WHERE id=?1", [id])?;
        }
        if let Some(v) = b.quota_mb {
            c.execute("UPDATE users SET quota_mb=?2 WHERE id=?1", params![id, v.clamp(-1, 1 << 30)])?;
        }
        if let Some(v) = &b.grants {
            c.execute("UPDATE users SET grants=?2 WHERE id=?1", params![id, known_perms(v)])?;
        }
        if let Some(v) = &b.denies {
            c.execute("UPDATE users SET denies=?2 WHERE id=?1", params![id, known_perms(v)])?;
        }
        if let Some(v) = &b.note {
            c.execute("UPDATE users SET note=?2 WHERE id=?1", params![id, v.trim().chars().take(300).collect::<String>()])?;
        }
        if let Some(hash) = &hash {
            c.execute("UPDATE users SET pass_hash=?2 WHERE id=?1", params![id, hash])?;
        }
        if b.disabled == Some(true) || (hash.is_some() && id != me.id) {
            c.execute("DELETE FROM sessions WHERE user_id=?1", [id])?;
        }
        c.commit()?;
        name
    };
    auth::forget_tickets(&app, id);
    let changed = [
        b.role.map(|r| format!("rôle {r}")),
        b.disabled.map(|d| if d { "désactivé".into() } else { "réactivé".into() }),
        b.approve.filter(|a| *a).map(|_| "validé".into()),
        hash.map(|_| "mot de passe réinitialisé".into()),
        b.quota_mb.map(|q| format!("quota {q}")),
        (b.grants.is_some() || b.denies.is_some()).then(|| "permissions".into()),
    ];
    let changed: Vec<String> = changed.into_iter().flatten().collect();
    note(&app, &me, &origin, "user_edit", &format!("{name} : {}", changed.join(", ")));
    Ok(Json(()))
}

/// Les packs du compte supprimé reviennent à l'administrateur : rien ne reste sans propriétaire.
pub async fn delete_user(State(app): State<Shared>, Admin(me): Admin, origin: Origin, Path(id): Path<i64>) -> Res<Json<()>> {
    if id == me.id {
        return Err(bad("Impossible de supprimer ton propre compte"));
    }
    let name = {
        let mut db = app.db.lock().unwrap();
        let c = db.transaction()?;
        let (name, _) = name_of(&c, id)?;
        c.execute("UPDATE packs SET owner_id=?2 WHERE owner_id=?1", params![id, me.id])?;
        c.execute("UPDATE samples SET added_by=?2 WHERE added_by=?1", params![id, me.id])?;
        c.execute("DELETE FROM users WHERE id=?1", [id])?;
        c.commit()?;
        name
    };
    auth::forget_tickets(&app, id);
    note(&app, &me, &origin, "user_delete", &name);
    Ok(Json(()))
}

pub async fn sign_out(State(app): State<Shared>, Admin(me): Admin, origin: Origin, Path(id): Path<i64>) -> Res<Json<()>> {
    if id == me.id {
        return Err(bad("Tes propres sessions se gèrent dans les réglages"));
    }
    let name = {
        let c = app.db.lock().unwrap();
        let (name, _) = name_of(&c, id)?;
        c.execute("DELETE FROM sessions WHERE user_id=?1", [id])?;
        name
    };
    auth::forget_tickets(&app, id);
    note(&app, &me, &origin, "user_sign_out", &name);
    Ok(Json(()))
}

/* ---------- invitations ---------- */

pub async fn invites(State(app): State<Shared>, _: Admin) -> Res<Json<Vec<Value>>> {
    let c = app.db.lock().unwrap();
    let rows = c
        .prepare("SELECT id,role,uses,expires,note,created_at FROM invites ORDER BY id DESC")?
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "role": r.get::<_, String>(1)?, "uses": r.get::<_, i64>(2)?,
                "expires": r.get::<_, i64>(3)?, "note": r.get::<_, String>(4)?, "created_at": r.get::<_, i64>(5)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct NewInvite {
    role: String,
    uses: i64,
    days: i64,
    #[serde(default)]
    note: String,
}

/// Le code n'est montré qu'à sa création : seule son empreinte est conservée.
pub async fn add_invite(State(app): State<Shared>, Admin(me): Admin, origin: Origin, Json(b): Json<NewInvite>) -> Res<Json<Value>> {
    if !policy::is_role(&b.role) {
        return Err(bad("Rôle inconnu"));
    }
    let code = random_token()[..24].to_string();
    let expires = if b.days <= 0 { 0 } else { now() + b.days.min(365) * 86_400 };
    let text: String = b.note.trim().chars().take(100).collect();
    app.db.lock().unwrap().execute(
        "INSERT INTO invites(code,role,uses,expires,note,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
        params![auth::digest(&code), b.role, b.uses.clamp(1, 1000), expires, text, now()],
    )?;
    note(&app, &me, &origin, "invite_add", &format!("{} {text}", b.role));
    Ok(Json(json!({ "code": code })))
}

pub async fn delete_invite(State(app): State<Shared>, Admin(me): Admin, origin: Origin, Path(id): Path<i64>) -> Res<Json<()>> {
    app.db.lock().unwrap().execute("DELETE FROM invites WHERE id=?1", [id])?;
    note(&app, &me, &origin, "invite_delete", &id.to_string());
    Ok(Json(()))
}

/* ---------- réglages ---------- */

pub async fn settings(State(app): State<Shared>, _: Admin, origin: Origin) -> Res<Json<Value>> {
    let p = app.policy().clone();
    let roles: Vec<Value> = policy::ROLES
        .iter()
        .map(|(key, label)| json!({ "key": key, "label": label, "perms": p.role_perms(key) }))
        .collect();
    Ok(Json(json!({
        "settings": p,
        "perms": policy::PERMS,
        "roles": roles,
        "modules": policy::MODULES,
        "server": { "registration": app.cfg.allow_registration, "max_upload_mb": app.cfg.max_upload >> 20 },
        "your_ip": origin.address(),
        "ip_rules_ignored": app.cfg.ignore_ip_rules,
    })))
}

/// Seules les clés envoyées changent.
pub async fn save_settings(
    State(app): State<Shared>,
    Admin(me): Admin,
    headers: HeaderMap,
    extensions: Extensions,
    Json(change): Json<serde_json::Map<String, Value>>,
) -> Res<Json<()>> {
    let mut merged = serde_json::to_value(app.policy().clone()).map_err(anyhow::Error::from)?;
    let keys: Vec<String> = change.keys().cloned().collect();
    for (key, value) in change {
        match merged.get_mut(&key) {
            Some(slot) => *slot = value,
            None => return Err(bad(format!("Réglage inconnu : {key}"))),
        }
    }
    let mut next: Settings = serde_json::from_value(merged).map_err(|_| bad("Valeur de réglage invalide"))?;
    next.check()?;
    let ip = policy::resolve_ip(next.trust_proxy, &headers, &extensions);
    if !app.cfg.ignore_ip_rules && !next.allows(ip) {
        let shown = ip.map_or("inconnue".into(), |ip| ip.to_string());
        return Err(bad(format!("Refusé : ta propre adresse ({shown}) serait bloquée")));
    }
    next.save(&app.db.lock().unwrap())?;
    *app.policy.write().unwrap() = next;
    // Les droits ont pu changer : les liens temporaires repartent de zéro.
    app.tickets.lock().unwrap().clear();
    let address = ip.map(|ip| ip.to_string()).unwrap_or_default();
    audit(&app, Some((me.id, &me.username)), "settings", &keys.join(", "), &address);
    Ok(Json(()))
}

/* ---------- état, journal et entretien ---------- */

fn folder_size(dir: &FsPath) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

pub async fn overview(State(app): State<Shared>, _: Admin) -> Res<Json<Value>> {
    let counts: Vec<i64> = {
        let c = app.db.lock().unwrap();
        let day = now() - 86_400;
        c.query_row(
            "SELECT (SELECT COUNT(*) FROM users), (SELECT COUNT(*) FROM users WHERE pending=1),
                    (SELECT COUNT(*) FROM sessions WHERE expires>?1), (SELECT COUNT(*) FROM packs),
                    (SELECT COUNT(*) FROM samples), (SELECT IFNULL(SUM(size),0) FROM samples WHERE root='up'),
                    (SELECT IFNULL(SUM(size),0) FROM samples WHERE root<>'up'),
                    (SELECT COUNT(*) FROM audit WHERE action='login_failed' AND at>?2),
                    (SELECT COUNT(*) FROM samples WHERE status=2)",
            params![now(), day],
            |r| (0..9).map(|i| r.get(i)).collect(),
        )?
    };
    let data = app.cfg.data_dir.clone();
    let (preview, database) = tokio::task::spawn_blocking(move || {
        let database: u64 = ["legasplice.db", "legasplice.db-wal"]
            .iter()
            .filter_map(|f| std::fs::metadata(data.join(f)).ok())
            .map(|m| m.len())
            .sum();
        (folder_size(&data.join("preview")), database)
    })
    .await?;
    Ok(Json(json!({
        "users": counts[0], "pending": counts[1], "sessions": counts[2], "packs": counts[3], "samples": counts[4],
        "uploads": counts[5], "library": counts[6], "failed_logins": counts[7], "errors": counts[8],
        "preview": preview, "database": database,
    })))
}

#[derive(Deserialize)]
pub struct Search {
    #[serde(default)]
    q: String,
    #[serde(default)]
    offset: i64,
}

pub async fn journal(State(app): State<Shared>, _: Admin, Query(s): Query<Search>) -> Res<Json<Value>> {
    let c = app.db.lock().unwrap();
    let q = s.q.trim().to_lowercase();
    let filter = "?1='' OR instr(lower(username||' '||action||' '||detail||' '||ip), ?1)>0";
    let total: i64 = c.query_row(&format!("SELECT COUNT(*) FROM audit WHERE {filter}"), [&q], |r| r.get(0))?;
    let items: Vec<Value> = c
        .prepare(&format!("SELECT at,username,action,detail,ip FROM audit WHERE {filter} ORDER BY id DESC LIMIT 100 OFFSET ?2"))?
        .query_map(params![q, s.offset.max(0)], |r| {
            Ok(json!({
                "at": r.get::<_, i64>(0)?, "username": r.get::<_, String>(1)?, "action": r.get::<_, String>(2)?,
                "detail": r.get::<_, String>(3)?, "ip": r.get::<_, String>(4)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(json!({ "total": total, "items": items })))
}

#[derive(Deserialize)]
pub struct Task {
    action: String,
}

pub async fn maintenance(
    State(app): State<Shared>,
    Admin(me): Admin,
    origin: Origin,
    headers: HeaderMap,
    Json(t): Json<Task>,
) -> Res<Json<Value>> {
    let message = match t.action.as_str() {
        "rescan" => {
            scan::request(&app, false);
            "Analyse relancée"
        }
        "prune" => {
            scan::request(&app, true);
            "Analyse relancée, les fichiers disparus seront retirés"
        }
        "retry" => {
            app.db.lock().unwrap().execute("UPDATE samples SET status=0 WHERE status=2", [])?;
            scan::request(&app, false);
            "Les fichiers en erreur sont réanalysés"
        }
        "genres" => {
            db::fill_genres(&app.db.lock().unwrap(), None)?;
            "Genres détectés recalculés"
        }
        "vacuum" => {
            app.db.lock().unwrap().execute_batch("VACUUM")?;
            "Base compactée"
        }
        "previews" => {
            let dir = app.cfg.data_dir.join("preview");
            for entry in std::fs::read_dir(dir)?.filter_map(Result::ok) {
                let _ = std::fs::remove_file(entry.path());
            }
            "Écoutes converties effacées"
        }
        "purge" => {
            policy::purge(&app)?;
            "Sessions échues et vieilles entrées du journal effacées"
        }
        "unlock" => {
            app.attempts.lock().unwrap().clear();
            "Blocages de connexion levés"
        }
        "logout_all" => {
            let here = auth::cookie_digest(&headers);
            app.db.lock().unwrap().execute("DELETE FROM sessions WHERE token<>?1", [here])?;
            app.tickets.lock().unwrap().clear();
            "Tous les autres appareils sont déconnectés"
        }
        _ => return Err(bad("Action inconnue")),
    };
    note(&app, &me, &origin, "maintenance", &t.action);
    Ok(Json(json!({ "message": message })))
}

/// Copie cohérente de la base, sans les sessions ouvertes.
pub async fn backup(State(app): State<Shared>, Admin(me): Admin, origin: Origin, req: Request) -> Res<Response> {
    let copy = app.cfg.data_dir.join("tmp").join(format!("{}.db", random_token()));
    app.db.lock().unwrap().execute("VACUUM INTO ?1", [copy.to_string_lossy().into_owned()])?;
    {
        let c = Connection::open(&copy)?;
        c.execute_batch("DELETE FROM sessions; VACUUM")?;
    }
    note(&app, &me, &origin, "backup", "");
    let mut response = serve(copy.clone(), req).await?;
    response.headers_mut().insert(header::CONTENT_DISPOSITION, attachment("legabrowser-sauvegarde.db"));
    // Le fichier temporaire part avec le prochain démarrage ; sous Linux il peut partir tout de suite.
    #[cfg(unix)]
    let _ = std::fs::remove_file(&copy);
    Ok(response)
}

/* ---------- étiquetage des packs ---------- */

struct Tagged {
    id: i64,
    name: String,
    genre: String,
    vendor: String,
    owner: Option<i64>,
    row: Value,
}

/// Les packs que ce compte peut étiqueter.
fn taggable(c: &Connection, user: &User) -> Res<Vec<Tagged>> {
    let detected = packs::detected_genres(c)?;
    let known = packs::vendors(c)?;
    let mut tags: HashMap<i64, HashMap<String, usize>> = HashMap::new();
    let mut st = c.prepare("SELECT pack_id,tags FROM samples WHERE tags<>''")?;
    let mut found = st.query([])?;
    while let Some(r) = found.next()? {
        let counts = tags.entry(r.get(0)?).or_default();
        for tag in r.get::<_, String>(1)?.split(',').filter(|t| !t.is_empty()) {
            *counts.entry(tag.to_string()).or_default() += 1;
        }
    }
    let sql = Sql::visible(user);
    let rows = c
        .prepare(&format!(
            "SELECT p.id,p.name,p.source,p.genre,p.vendor,p.visibility,p.owner_id,u.username,
                    COUNT(s.id),IFNULL(SUM(s.tags<>''),0),p.cover<>''
             FROM packs p LEFT JOIN users u ON u.id=p.owner_id LEFT JOIN samples s ON s.pack_id=p.id
             WHERE {} GROUP BY p.id ORDER BY p.name COLLATE NOCASE",
            sql.where_sql()
        ))?
        .query_map(params_from_iter(sql.params), |r| {
            let (id, name, genre, vendor): (i64, String, String, String) = (r.get(0)?, r.get(1)?, r.get(3)?, r.get(4)?);
            let owner: Option<i64> = r.get(6)?;
            let mut top: Vec<(&String, &usize)> = tags.get(&id).map(|t| t.iter().collect()).unwrap_or_default();
            top.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let row = json!({
                "id": id, "name": name, "source": r.get::<_, String>(2)?, "genre": genre, "vendor": vendor,
                "genres": detected.get(&id).cloned().unwrap_or_default(),
                "maker": packs::maker(&vendor, &name, &known),
                "visibility": r.get::<_, String>(5)?, "owner_id": owner, "owner": r.get::<_, Option<String>>(7)?,
                "count": r.get::<_, i64>(8)?, "tagged": r.get::<_, i64>(9)?,
                "cover": r.get::<_, bool>(10)?,
                "tags": top.iter().take(8).map(|t| t.0).collect::<Vec<_>>(),
            });
            Ok(Tagged { id, name, genre, vendor, owner, row })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().filter(|p| user.may_edit(p.owner)).collect())
}

pub async fn packs(State(app): State<Shared>, user: User) -> Res<Json<Value>> {
    user.need("edit_all")?;
    let c = app.db.lock().unwrap();
    let found = taggable(&c, &user)?;
    let mut genres: Vec<String> = meta::genre_names().map(str::to_string).collect();
    genres.extend(found.iter().flat_map(|p| p.genre.split(',').map(|g| g.trim().to_string())).filter(|g| !g.is_empty()));
    genres.sort_by_key(|g| g.to_lowercase());
    genres.dedup_by_key(|g| g.to_lowercase());
    let vendors: Vec<String> = c
        .prepare("SELECT name FROM vendors UNION SELECT vendor FROM packs WHERE vendor<>'' ORDER BY 1 COLLATE NOCASE")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let rows: Vec<Value> = found.into_iter().map(|p| p.row).collect();
    Ok(Json(json!({ "packs": rows, "genres": genres, "vendors": vendors })))
}

#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Bulk {
    ids: Vec<i64>,
    genre: Option<String>,
    vendor: Option<String>,
    add_tags: Vec<String>,
    remove_tags: Vec<String>,
    visibility: Option<String>,
    owner: Option<i64>,
    /// Remplit un genre vide avec celui détecté.
    adopt_genre: bool,
    /// Remplit un constructeur vide avec celui reconnu dans le nom.
    adopt_vendor: bool,
    /// Recalcule catégorie, type, mots-clés issus des dossiers/noms et genre de chaque sample.
    infer_samples: bool,
}

fn clean_tags(tags: &[String]) -> Vec<String> {
    tags.iter()
        .map(|t| t.trim().to_lowercase().replace(',', " "))
        .filter(|t| !t.is_empty() && t.len() <= 60)
        .take(30)
        .collect()
}

fn register_vendor(c: &Connection, name: &str) -> rusqlite::Result<usize> {
    c.execute("INSERT OR IGNORE INTO vendors(name) VALUES(?1)", [name])
}

/// Ajoute et retire des mots-clés sur tous les fichiers d'un pack ; renvoie le nombre de fichiers changés.
fn retag(c: &Connection, pack: i64, add: &[String], remove: &[String]) -> rusqlite::Result<usize> {
    let files: Vec<(i64, String)> = c
        .prepare_cached("SELECT id,tags FROM samples WHERE pack_id=?1")?
        .query_map([pack], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut changed = 0;
    for (id, before) in files {
        let mut tags: Vec<&str> = before.split(',').filter(|t| !t.is_empty() && !remove.iter().any(|r| r == t)).collect();
        for tag in add {
            if !tags.contains(&tag.as_str()) && tags.len() < 30 {
                tags.push(tag);
            }
        }
        let after = if tags.is_empty() { String::new() } else { format!(",{},", tags.join(",")) };
        if after != before {
            c.prepare_cached("UPDATE samples SET tags=?2, tags_src='user' WHERE id=?1")?.execute(params![id, after])?;
            changed += 1;
        }
    }
    Ok(changed)
}

/// Recalcule les métadonnées automatiques d'un pack sans toucher aux corrections manuelles.
/// Le genre doit aussi suivre une modification de genre du pack, même sans reclassement complet.
fn refresh_samples(c: &Connection, pack: i64, name: &str, genre: &str, infer: bool) -> rusqlite::Result<usize> {
    let rows: Vec<(i64, String, String, Option<f64>)> = c
        .prepare_cached("SELECT id,rel_path,family,duration FROM samples WHERE pack_id=?1")?
        .query_map([pack], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    for (id, rel, family, duration) in &rows {
        let inner = rel.split_once('/').map_or(rel.as_str(), |x| x.1);
        let sample_genre = meta::sample_genre(name, genre, inner);
        if infer {
            let m = meta::parse(&meta::sorting_path(name, rel));
            let named = m.kind.filter(|_| family == "audio");
            let kind = named.or_else(|| duration.filter(|_| family == "audio").map(|d| meta::kind_from_duration(d, m.category)));
            let kind_src = kind.map(|_| if named.is_some() { "file" } else { "audio" });
            let tags = if m.tags.is_empty() { String::new() } else { format!(",{},", m.tags.join(",")) };
            c.prepare_cached(
                "UPDATE samples SET genre=?2,
                    category=CASE WHEN category_src='user' THEN category ELSE ?3 END,
                    kind=CASE WHEN kind_src='user' THEN kind ELSE ?4 END,
                    kind_src=CASE WHEN kind_src='user' THEN kind_src ELSE ?5 END,
                    tags=CASE WHEN tags_src='user' THEN tags ELSE ?6 END
                 WHERE id=?1",
            )?
            .execute(params![id, sample_genre, m.category, kind, kind_src, tags])?;
        } else {
            c.prepare_cached("UPDATE samples SET genre=?2 WHERE id=?1 AND genre<>?2")?
                .execute(params![id, sample_genre])?;
        }
    }
    Ok(rows.len())
}

pub async fn bulk(State(app): State<Shared>, user: User, origin: Origin, Json(b): Json<Bulk>) -> Res<Json<Value>> {
    user.need("edit_all")?;
    if b.ids.is_empty() || b.ids.len() > 2000 {
        return Err(bad("Sélection de 1 à 2000 packs"));
    }
    if (b.visibility.is_some() || b.owner.is_some()) && !user.is_admin {
        return Err(forbidden());
    }
    if b.visibility.as_deref().is_some_and(|v| v != "shared" && v != "private") {
        return Err(bad("Visibilité inconnue"));
    }
    let clip = |s: &str| s.trim().chars().take(60).collect::<String>();
    let (add, remove) = (clean_tags(&b.add_tags), clean_tags(&b.remove_tags));
    let (updated, files, classified) = {
        let mut db = app.db.lock().unwrap();
        let tx = db.transaction()?;
        if let Some(owner) = b.owner {
            name_of(&tx, owner)?;
        }
        let known = packs::vendors(&tx)?;
        let detected = packs::detected_genres(&tx)?;
        let allowed = taggable(&tx, &user)?;
        let (mut updated, mut files, mut classified) = (0, 0, 0);
        for pack in allowed.iter().filter(|p| b.ids.contains(&p.id)) {
            let mut genre = b.genre.as_deref().map(clip);
            if genre.is_none() && b.adopt_genre && pack.genre.is_empty() {
                genre = detected.get(&pack.id).and_then(|g| g.first().cloned());
            }
            if let Some(genre) = &genre {
                tx.execute("UPDATE packs SET genre=?2 WHERE id=?1", params![pack.id, genre])?;
            }
            let mut vendor = b.vendor.as_deref().map(clip);
            if vendor.is_none() && b.adopt_vendor && pack.vendor.is_empty() {
                vendor = Some(packs::maker("", &pack.name, &known)).filter(|v| !v.is_empty());
            }
            if let Some(vendor) = vendor {
                if !vendor.is_empty() {
                    register_vendor(&tx, &vendor)?;
                }
                tx.execute("UPDATE packs SET vendor=?2 WHERE id=?1", params![pack.id, vendor])?;
            }
            if let Some(v) = &b.visibility {
                tx.execute("UPDATE packs SET visibility=?2 WHERE id=?1", params![pack.id, v])?;
            }
            if let Some(owner) = b.owner {
                tx.execute("UPDATE packs SET owner_id=?2 WHERE id=?1", params![pack.id, owner])?;
            }
            if !add.is_empty() || !remove.is_empty() {
                files += retag(&tx, pack.id, &add, &remove)?;
            }
            if b.infer_samples || genre.is_some() {
                classified += refresh_samples(&tx, pack.id, &pack.name, genre.as_deref().unwrap_or(&pack.genre), b.infer_samples)?;
            }
            updated += 1;
        }
        tx.commit()?;
        (updated, files, classified)
    };
    let names: BTreeMap<&str, bool> = [
        ("genre", b.genre.is_some() || b.adopt_genre),
        ("constructeur", b.vendor.is_some() || b.adopt_vendor),
        ("mots-clés", !add.is_empty() || !remove.is_empty()),
        ("classement des samples", b.infer_samples),
        ("visibilité", b.visibility.is_some()),
        ("propriétaire", b.owner.is_some()),
    ]
    .into();
    let what: Vec<&str> = names.into_iter().filter(|n| n.1).map(|n| n.0).collect();
    audit(&app, Some((user.id, &user.username)), "pack_bulk", &format!("{updated} pack(s) : {}", what.join(", ")), &origin.address());
    Ok(Json(json!({ "updated": updated, "files": files, "classified": classified })))
}

/// Reçoit une image du PC et la place à la racine physique du pack.
pub async fn upload_cover(State(app): State<Shared>, user: User, origin: Origin, Path(id): Path<i64>, data: Bytes) -> Res<Json<Value>> {
    user.need("edit_all")?;
    let ext = covers::uploaded_extension(&data).ok_or_else(|| bad("Cover : image JPEG, PNG, WebP, GIF ou BMP de 10 Mo maximum attendue"))?;
    let digest = format!("{:x}", Sha256::digest(&data));
    let filename = format!("{}{}.{}", covers::PERSONAL_PREFIX, &digest[..16], ext);
    // Même ordre de verrouillage que l'analyse : dossier principal, puis base.
    let _library_guard = app.scan.library.lock().unwrap();
    let library = app.library_dir();
    let (source, name, dir, owner, previous): (String, String, String, Option<i64>, String) = app.db.lock().unwrap()
        .query_row("SELECT source,name,dir,owner_id,cover FROM packs WHERE id=?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .optional()?
        .ok_or_else(not_found)?;
    if !user.may_edit(owner) {
        return Err(forbidden());
    }
    let folder = if source == "lib" {
        library.join(&name)
    } else if dir.is_empty() {
        app.cfg.data_dir.join("uploads").join(id.to_string())
    } else {
        FsPath::new(&dir).to_path_buf()
    };
    if !folder.is_dir() {
        return Err(bad("Dossier du pack introuvable sur le serveur"));
    }
    let target = folder.join(&filename);
    let created = !target.is_file();
    if created {
        let temporary = folder.join(format!(".legasplice-cover-{}.tmp", crate::auth::random_token()));
        std::fs::write(&temporary, &data)?;
        if let Err(e) = std::fs::rename(&temporary, &target) {
            let _ = std::fs::remove_file(&temporary);
            return Err(e.into());
        }
    }
    if let Err(e) = app.db.lock().unwrap().execute("UPDATE packs SET cover=?2 WHERE id=?1", params![id, filename]) {
        if created {
            let _ = std::fs::remove_file(&target);
        }
        return Err(e.into());
    }
    if previous != filename && previous.starts_with(covers::PERSONAL_PREFIX) && !previous.contains('/') && !previous.contains('\\') {
        let _ = std::fs::remove_file(folder.join(previous));
    }
    audit(&app, Some((user.id, &user.username)), "pack_cover", &name, &origin.address());
    Ok(Json(json!({ "cover": filename })))
}

/* ---------- constructeurs ---------- */

pub async fn vendors(State(app): State<Shared>, user: User) -> Res<Json<Value>> {
    let c = app.db.lock().unwrap();
    let known = packs::vendors(&c)?;
    let sql = Sql::visible(&user);
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    {
        let mut st = c.prepare(&format!("SELECT p.vendor,p.name FROM packs p WHERE {}", sql.where_sql()))?;
        let mut rows = st.query(params_from_iter(sql.params))?;
        while let Some(r) = rows.next()? {
            let name = packs::maker(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?, &known);
            if !name.is_empty() {
                counts.entry(name.to_lowercase()).or_insert((name, 0)).1 += 1;
            }
        }
    }
    let mut list: Vec<Value> = c
        .prepare("SELECT id,name,aliases,website,note FROM vendors ORDER BY name COLLATE NOCASE")?
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "aliases": r.get::<_, String>(2)?,
                "website": r.get::<_, String>(3)?, "note": r.get::<_, String>(4)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    for v in &mut list {
        let key = v["name"].as_str().unwrap_or("").to_lowercase();
        v["packs"] = json!(counts.remove(&key).map_or(0, |c| c.1));
    }
    let mut found: Vec<(String, usize)> = counts.into_values().collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let found: Vec<Value> = found.into_iter().map(|f| json!({ "name": f.0, "packs": f.1 })).collect();
    Ok(Json(json!({ "vendors": list, "found": found })))
}

#[derive(Deserialize)]
pub struct VendorForm {
    name: String,
    #[serde(default)]
    aliases: String,
    #[serde(default)]
    website: String,
    #[serde(default)]
    note: String,
}

/// Enregistre la fiche et rattache les packs saisis sous l'ancien nom ou sous un autre nom connu.
fn save_vendor(c: &mut Connection, id: Option<i64>, f: &VendorForm) -> Res<i64> {
    let name: String = f.name.trim().replace(',', " ").chars().take(60).collect();
    if name.is_empty() {
        return Err(bad("Nom requis"));
    }
    let aliases: Vec<String> = f.aliases.split(',').map(|a| a.trim().chars().take(60).collect::<String>()).filter(|a| !a.is_empty()).take(20).collect();
    let website: String = f.website.trim().chars().take(200).collect();
    if !website.is_empty() && !website.starts_with("https://") && !website.starts_with("http://") {
        return Err(bad("Adresse du site : elle commence par http:// ou https://"));
    }
    let text: String = f.note.trim().chars().take(300).collect();
    let tx = c.transaction()?;
    let taken: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM vendors WHERE name=?1 AND id IS NOT ?2)",
        params![name, id],
        |r| r.get(0),
    )?;
    if taken {
        return Err(bad("Ce constructeur existe déjà"));
    }
    let id = match id {
        Some(id) => {
            let old: String = tx
                .query_row("SELECT name FROM vendors WHERE id=?1", [id], |r| r.get(0))
                .optional()?
                .ok_or_else(not_found)?;
            tx.execute("UPDATE packs SET vendor=?2 WHERE vendor=?1 COLLATE NOCASE", params![old, name])?;
            tx.execute(
                "UPDATE vendors SET name=?2, aliases=?3, website=?4, note=?5 WHERE id=?1",
                params![id, name, aliases.join(", "), website, text],
            )?;
            id
        }
        None => {
            tx.execute(
                "INSERT INTO vendors(name,aliases,website,note) VALUES(?1,?2,?3,?4)",
                params![name, aliases.join(", "), website, text],
            )?;
            tx.last_insert_rowid()
        }
    };
    for alias in &aliases {
        tx.execute("UPDATE packs SET vendor=?2 WHERE vendor=?1 COLLATE NOCASE", params![alias, name])?;
        tx.execute("DELETE FROM vendors WHERE name=?1 AND id<>?2", params![alias, id])?;
    }
    tx.commit()?;
    Ok(id)
}

pub async fn add_vendor(State(app): State<Shared>, user: User, origin: Origin, Json(f): Json<VendorForm>) -> Res<Json<Value>> {
    user.need("edit_all")?;
    let id = save_vendor(&mut app.db.lock().unwrap(), None, &f)?;
    audit(&app, Some((user.id, &user.username)), "vendor_add", f.name.trim(), &origin.address());
    Ok(Json(json!({ "id": id })))
}

pub async fn edit_vendor(
    State(app): State<Shared>,
    user: User,
    origin: Origin,
    Path(id): Path<i64>,
    Json(f): Json<VendorForm>,
) -> Res<Json<()>> {
    user.need("edit_all")?;
    save_vendor(&mut app.db.lock().unwrap(), Some(id), &f)?;
    audit(&app, Some((user.id, &user.username)), "vendor_edit", f.name.trim(), &origin.address());
    Ok(Json(()))
}

pub async fn delete_vendor(State(app): State<Shared>, user: User, origin: Origin, Path(id): Path<i64>) -> Res<Json<()>> {
    user.need("edit_all")?;
    app.db.lock().unwrap().execute("DELETE FROM vendors WHERE id=?1", [id])?;
    audit(&app, Some((user.id, &user.username)), "vendor_delete", &id.to_string(), &origin.address());
    Ok(Json(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(marker: u8) -> Bytes {
        let mut data = vec![marker; 100];
        data[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        data[12..16].copy_from_slice(b"IHDR");
        Bytes::from(data)
    }

    #[tokio::test]
    async fn personal_cover_is_written_at_pack_root_and_replaced() {
        let base = std::env::temp_dir().join(format!("legasplice-cover-test-{}", auth::random_token()));
        let folder = base.join("library").join("Kit");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(base.join("data")).unwrap();
        let cfg = crate::Config {
            library_dir: base.join("library"), data_dir: base.join("data"),
            allow_registration: false, secure_cookie: false, max_upload: 1 << 20,
            ignore_ip_rules: false,
        };
        let db = db::open(&cfg.data_dir.join("legasplice.db")).unwrap();
        db.execute("INSERT INTO packs(id,source,name,created_at) VALUES(7,'lib','Kit',0)", []).unwrap();
        let app = std::sync::Arc::new(crate::App::new(cfg, db));
        let user = User { id: 1, username: "admin".into(), is_admin: true, ..User::default() };
        let origin = Origin { ip: None, agent: String::new() };
        let first = image(1);
        let saved = upload_cover(State(app.clone()), user.clone(), origin, Path(7), first.clone()).await
            .unwrap_or_else(|e| panic!("{}", e.1));
        let old = saved.0["cover"].as_str().unwrap().to_string();
        assert_eq!(std::fs::read(folder.join(&old)).unwrap(), first);
        let stored: String = app.db.lock().unwrap().query_row("SELECT cover FROM packs WHERE id=7", [], |r| r.get(0)).unwrap();
        assert_eq!(stored, old);

        let second = image(2);
        let saved = upload_cover(State(app.clone()), user, Origin { ip: None, agent: String::new() }, Path(7), second.clone()).await
            .unwrap_or_else(|e| panic!("{}", e.1));
        let new = saved.0["cover"].as_str().unwrap().to_string();
        assert_ne!(new, old);
        assert_eq!(std::fs::read(folder.join(&new)).unwrap(), second);
        assert!(!folder.join(&old).exists());
        assert_eq!(covers::find(&folder), new);
        let stored: String = app.db.lock().unwrap().query_row("SELECT cover FROM packs WHERE id=7", [], |r| r.get(0)).unwrap();
        assert_eq!(stored, new);
        drop(app);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn reclassification_uses_names_without_overwriting_manual_edits() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE samples(
                id INTEGER PRIMARY KEY, pack_id INTEGER, rel_path TEXT, family TEXT, duration REAL,
                genre TEXT NOT NULL DEFAULT '', category TEXT NOT NULL DEFAULT 'autre', category_src TEXT,
                kind TEXT, kind_src TEXT, tags TEXT NOT NULL DEFAULT '', tags_src TEXT
            );
            INSERT INTO samples(id,pack_id,rel_path,family,genre,category,category_src,kind,kind_src,tags,tags_src)
                VALUES(1,7,'7/Loops/Lead Loop.wav','audio','','vocal','user','oneshot','user',',manual,','user');
            INSERT INTO samples(id,pack_id,rel_path,family,genre)
                VALUES(2,7,'7/One Shots/Kick 01.wav','audio','');",
        )
        .unwrap();
        assert_eq!(refresh_samples(&c, 7, "Techno Tools", "House", true).unwrap(), 2);
        let manual: (String, String, String, String) = c.query_row(
            "SELECT genre,category,kind,tags FROM samples WHERE id=1", [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).unwrap();
        assert_eq!(manual, ("House".into(), "vocal".into(), "oneshot".into(), ",manual,".into()));
        let inferred: (String, String, String, String) = c.query_row(
            "SELECT genre,category,kind,tags FROM samples WHERE id=2", [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).unwrap();
        assert_eq!(inferred, ("House".into(), "kick".into(), "oneshot".into(), ",one shots,kick,oneshot,".into()));
    }
}
