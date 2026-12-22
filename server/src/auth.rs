use crate::db::now;
use crate::error::{bad, forbidden, AppError, Res};
use crate::policy::{self, audit, Origin};
use crate::Shared;
use argon2::password_hash::{rand_core::OsRng, PasswordHash, SaltString};
use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use axum::extract::{FromRequestParts, Path, State};
use axum::http::{header, request::Parts, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const DAY: i64 = 24 * 3600;
const COOKIE: &str = "ls_session";

#[derive(Clone, Default, Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub is_admin: bool,
    pub role: String,
    pub perms: Vec<String>,
}

impl User {
    pub fn can(&self, perm: &str) -> bool {
        self.is_admin || self.perms.iter().any(|p| p == perm)
    }

    pub fn need(&self, perm: &str) -> Res<()> {
        if self.can(perm) {
            Ok(())
        } else {
            Err(forbidden())
        }
    }

    /// Pour un pack ou un fichier que ce compte voit déjà.
    pub fn may_edit(&self, owner: Option<i64>) -> bool {
        self.can("edit_all") || (owner == Some(self.id) && self.can("edit"))
    }

    pub fn may_delete(&self, owner: Option<i64>) -> bool {
        self.is_admin || (owner == Some(self.id) && self.can("delete"))
    }
}

pub fn random_token() -> String {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("générateur aléatoire indisponible");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn digest(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|x| format!("{x:02x}")).collect()
}

fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|p| p.trim().strip_prefix(COOKIE)?.strip_prefix('=').map(str::to_string))
}

/// Compte tel que le voient les permissions du moment.
fn account(app: &Shared, id: i64, username: String, is_admin: bool, role: String, grants: &str, denies: &str) -> User {
    let policy = app.policy();
    let perms = policy.perms_of(is_admin, &role, grants, denies);
    let role = if is_admin {
        "admin".into()
    } else if policy::is_role(&role) {
        role
    } else {
        "member".into()
    };
    User { id, username, is_admin, role, perms }
}

/// Empreinte de la session qui fait la demande ; vide sans cookie.
pub fn cookie_digest(headers: &HeaderMap) -> String {
    cookie_token(headers).map(|t| digest(&t)).unwrap_or_default()
}

pub fn lookup(app: &Shared, headers: &HeaderMap) -> Res<Option<User>> {
    let Some(token) = cookie_token(headers) else { return Ok(None) };
    let token = digest(&token);
    let row = {
        let c = app.db.lock().unwrap();
        let row = c
            .query_row(
                "SELECT u.id,u.username,u.is_admin,u.role,u.grants,u.denies,s.last_seen
                 FROM sessions s JOIN users u ON u.id=s.user_id
                 WHERE s.token=?1 AND s.expires>?2 AND u.disabled=0 AND u.pending=0",
                params![token, now()],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, bool>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(6)?,
                    ))
                },
            )
            .optional()?;
        // Une écriture par minute au plus : chaque requête passe par ici.
        if let Some(r) = row.as_ref().filter(|r| now() - r.6 > 60) {
            c.execute("UPDATE sessions SET last_seen=?2 WHERE token=?1", params![token, now()])?;
            c.execute("UPDATE users SET last_seen=?2 WHERE id=?1", params![r.0, now()])?;
        }
        row
    };
    Ok(row.map(|r| account(app, r.0, r.1, r.2, r.3, &r.4, &r.5)))
}

impl FromRequestParts<Shared> for User {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self, Self::Rejection> {
        lookup(app, &parts.headers)?
            .ok_or_else(|| AppError(StatusCode::UNAUTHORIZED, "Connexion requise".into()))
    }
}

#[derive(Deserialize)]
pub struct Credentials {
    username: String,
    password: String,
    #[serde(default)]
    invite: String,
}

fn user_count(app: &Shared) -> Res<i64> {
    Ok(app.db.lock().unwrap().query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?)
}

pub async fn me(State(app): State<Shared>, headers: HeaderMap) -> Res<impl IntoResponse> {
    let user = lookup(&app, &headers)?;
    let first = user_count(&app)? == 0;
    let p = app.policy();
    let mode = if first { "open" } else { p.registration_mode(app.cfg.allow_registration) };
    let signed = user.is_some();
    Ok(Json(serde_json::json!({
        "user": user,
        "server_version": option_env!("LEGABROWSER_VERSION").unwrap_or("Développement"),
        "first_user": first,
        "registration_open": mode != "closed",
        "registration": mode,
        "service": {
            "site_name": p.site_name,
            "welcome": p.welcome,
            "accent": p.accent,
            "password_min": p.password_min,
            "announcement": if signed { p.announcement.as_str() } else { "" },
            "announcement_level": p.announcement_level,
            "start_page": p.start_page,
            "modules_off": p.modules_off,
            "default_visibility": p.default_visibility,
            "zip_downloads": p.zip_downloads,
            "maintenance": p.maintenance,
            "maintenance_message": p.maintenance_message,
        },
    })))
}

pub fn check_name(raw: &str) -> Res<String> {
    let name = raw.trim().to_string();
    if !(2..=32).contains(&name.chars().count())
        || !name.chars().all(|ch| ch.is_alphanumeric() || "-_. ".contains(ch))
    {
        return Err(bad("Pseudo : 2 à 32 caractères (lettres, chiffres, - _ .)"));
    }
    Ok(name)
}

pub fn check_password(app: &Shared, password: &str) -> Res<()> {
    match app.policy().password_problem(password) {
        Some(problem) => Err(bad(problem)),
        None => Ok(()),
    }
}

pub async fn hash_password(password: String) -> Res<String> {
    Ok(tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map(|h| h.to_string())
            .map_err(|e| anyhow::anyhow!("{e}"))
    })
    .await??)
}

async fn password_matches(password: String, hash: String) -> Res<bool> {
    Ok(tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
    })
    .await?)
}

/// Essais ratés récents, par adresse et par couple adresse-compte.
fn locked(app: &Shared, ip: &str, name: &str) -> Option<i64> {
    let (tries, window) = {
        let p = app.policy();
        (p.lockout_tries, i64::from(p.lockout_minutes) * 60)
    };
    if tries == 0 {
        return None;
    }
    let attempts = app.attempts.lock().unwrap();
    [(format!("{ip}|{name}"), tries), (ip.to_string(), tries.saturating_mul(5))]
        .iter()
        .filter_map(|(key, max)| attempts.get(key).filter(|a| a.0 >= *max && now() - a.1 < window))
        .map(|a| (window - (now() - a.1)) / 60 + 1)
        .max()
}

fn failed(app: &Shared, ip: &str, name: &str) {
    let window = i64::from(app.policy().lockout_minutes) * 60;
    let mut attempts = app.attempts.lock().unwrap();
    if attempts.len() > 5000 {
        attempts.retain(|_, a| now() - a.1 < window);
    }
    for key in [format!("{ip}|{name}"), ip.to_string()] {
        let entry = attempts.entry(key).or_insert((0, now()));
        if now() - entry.1 >= window {
            *entry = (0, now());
        }
        entry.0 += 1;
    }
}

fn too_many(minutes: i64) -> AppError {
    AppError(StatusCode::TOO_MANY_REQUESTS, format!("Trop d'essais : réessaie dans {minutes} min"))
}

fn open_session(app: &Shared, user: i64, kind: &str, origin: &Origin) -> Res<(String, i64)> {
    let (days, max) = {
        let p = app.policy();
        (if kind == "device" { p.device_days } else { p.session_days }, p.max_sessions)
    };
    let seconds = i64::from(days) * DAY;
    let token = random_token();
    let c = app.db.lock().unwrap();
    c.execute("DELETE FROM sessions WHERE expires<=?1", [now()])?;
    c.execute(
        "INSERT INTO sessions(token,user_id,expires,kind,created_at,last_seen,ip,agent) VALUES(?1,?2,?3,?4,?5,?5,?6,?7)",
        params![digest(&token), user, now() + seconds, kind, now(), origin.address(), origin.agent],
    )?;
    c.execute("UPDATE users SET last_seen=?2 WHERE id=?1", params![user, now()])?;
    if kind == "web" && max > 0 {
        c.execute(
            "DELETE FROM sessions WHERE user_id=?1 AND kind='web' AND token NOT IN
               (SELECT token FROM sessions WHERE user_id=?1 AND kind='web' ORDER BY created_at DESC, rowid DESC LIMIT ?2)",
            params![user, max],
        )?;
    }
    Ok((token, seconds))
}

fn session(app: &Shared, user: User, origin: &Origin) -> Res<Response> {
    let (token, seconds) = open_session(app, user.id, "web", origin)?;
    let secure = if app.cfg.secure_cookie { "; Secure" } else { "" };
    let cookie = format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={seconds}{secure}");
    Ok(([(header::SET_COOKIE, cookie)], Json(user)).into_response())
}

/// Session de l'application Windows : la synchronisation de l'onglet FL tourne sans navigateur.
pub async fn device(State(app): State<Shared>, user: User, origin: Origin) -> Res<Json<serde_json::Value>> {
    let (token, _) = open_session(&app, user.id, "device", &origin)?;
    Ok(Json(serde_json::json!({ "token": token })))
}

pub async fn register(State(app): State<Shared>, origin: Origin, Json(c): Json<Credentials>) -> Res<Response> {
    let name = check_name(&c.username)?;
    check_password(&app, &c.password)?;
    let ip = origin.address();
    if let Some(minutes) = locked(&app, &ip, "") {
        return Err(too_many(minutes));
    }
    let hash = hash_password(c.password).await?;
    let (mode, default_role) = {
        let p = app.policy();
        (p.registration_mode(app.cfg.allow_registration).to_string(), p.default_role.clone())
    };
    let code = c.invite.trim();
    let created = {
        let mut db = app.db.lock().unwrap();
        let tx = db.transaction()?;
        let first = tx.query_row("SELECT COUNT(*) FROM users", [], |r| r.get::<_, i64>(0))? == 0;
        let invite: Option<(i64, String)> = if first || code.is_empty() || mode == "closed" {
            None
        } else {
            tx.query_row(
                "SELECT id,role FROM invites WHERE code=?1 AND uses>0 AND (expires=0 OR expires>?2)",
                params![digest(code), now()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
        };
        if !first {
            if mode == "closed" {
                return Err(bad("Les inscriptions sont fermées"));
            }
            if !code.is_empty() && invite.is_none() {
                drop(tx);
                drop(db);
                failed(&app, &ip, "");
                return Err(bad("Code d'invitation invalide ou épuisé"));
            }
            if mode == "invite" && invite.is_none() {
                return Err(bad("Un code d'invitation est nécessaire"));
            }
        }
        let pending = !first && mode == "approval" && invite.is_none();
        let role = if first { String::new() } else { invite.as_ref().map_or(default_role, |i| i.1.clone()) };
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO users(username,pass_hash,is_admin,created_at,role,pending) VALUES(?1,?2,?3,?4,?5,?6)",
            params![name, hash, first, now(), role, pending],
        )?;
        if inserted == 0 {
            return Err(bad("Ce pseudo est déjà pris"));
        }
        let id = tx.last_insert_rowid();
        if let Some((invite, _)) = invite {
            tx.execute("UPDATE invites SET uses=uses-1 WHERE id=?1", [invite])?;
        }
        tx.commit()?;
        (id, first, pending, role)
    };
    let (id, first, pending, role) = created;
    audit(&app, Some((id, &name)), "register", if pending { "en attente de validation" } else { "" }, &ip);
    if pending {
        return Ok(Json(serde_json::json!({ "pending": true })).into_response());
    }
    let user = account(&app, id, name, first, role, "", "");
    session(&app, user, &origin)
}

pub async fn login(State(app): State<Shared>, origin: Origin, Json(c): Json<Credentials>) -> Res<Response> {
    let typed: String = c.username.trim().chars().take(32).collect();
    let (ip, key) = (origin.address(), typed.to_lowercase());
    if let Some(minutes) = locked(&app, &ip, &key) {
        return Err(too_many(minutes));
    }
    let row = app
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id,username,is_admin,role,grants,denies,disabled,pending,pass_hash FROM users WHERE username=?1",
            [&typed],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, bool>(6)?,
                    r.get::<_, bool>(7)?,
                    r.get::<_, String>(8)?,
                ))
            },
        )
        .optional()?;
    let matched = match &row {
        Some(r) => password_matches(c.password, r.8.clone()).await?,
        None => false,
    };
    let Some(r) = row.filter(|_| matched) else {
        failed(&app, &ip, &key);
        audit(&app, None, "login_failed", &typed, &ip);
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        return Err(AppError(StatusCode::UNAUTHORIZED, "Identifiants incorrects".into()));
    };
    app.attempts.lock().unwrap().remove(&format!("{ip}|{key}"));
    if r.6 || r.7 {
        let why = if r.6 { "Ce compte est désactivé" } else { "Compte en attente de validation par un administrateur" };
        audit(&app, Some((r.0, &r.1)), "login_refused", why, &ip);
        return Err(AppError(StatusCode::FORBIDDEN, why.into()));
    }
    audit(&app, Some((r.0, &r.1)), "login", "", &ip);
    let user = account(&app, r.0, r.1, r.2, r.3, &r.4, &r.5);
    session(&app, user, &origin)
}

pub async fn logout(State(app): State<Shared>, headers: HeaderMap) -> Res<impl IntoResponse> {
    if let Some(t) = cookie_token(&headers) {
        app.db.lock().unwrap().execute("DELETE FROM sessions WHERE token=?1", [digest(&t)])?;
    }
    let cookie = format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0");
    Ok(([(header::SET_COOKIE, cookie)], Json(serde_json::json!({}))))
}

#[derive(Deserialize)]
pub struct NewPassword {
    current: String,
    password: String,
}

/// Changer son mot de passe déconnecte tous les autres appareils.
pub async fn password(
    State(app): State<Shared>,
    user: User,
    origin: Origin,
    headers: HeaderMap,
    Json(b): Json<NewPassword>,
) -> Res<Json<()>> {
    check_password(&app, &b.password)?;
    let (ip, key) = (origin.address(), user.username.to_lowercase());
    if let Some(minutes) = locked(&app, &ip, &key) {
        return Err(too_many(minutes));
    }
    let hash: String = app.db.lock().unwrap().query_row("SELECT pass_hash FROM users WHERE id=?1", [user.id], |r| r.get(0))?;
    if !password_matches(b.current, hash).await? {
        failed(&app, &ip, &key);
        return Err(bad("Mot de passe actuel incorrect"));
    }
    let hash = hash_password(b.password).await?;
    let here = cookie_digest(&headers);
    {
        let c = app.db.lock().unwrap();
        c.execute("UPDATE users SET pass_hash=?2 WHERE id=?1", params![user.id, hash])?;
        c.execute("DELETE FROM sessions WHERE user_id=?1 AND token<>?2", params![user.id, here])?;
    }
    audit(&app, Some((user.id, &user.username)), "password", "", &ip);
    Ok(Json(()))
}

/// Une session se désigne par le début de son empreinte, qui ne permet pas de l'utiliser.
pub async fn sessions(State(app): State<Shared>, user: User, headers: HeaderMap) -> Res<Json<Vec<serde_json::Value>>> {
    let here = cookie_digest(&headers);
    let c = app.db.lock().unwrap();
    let rows = c
        .prepare(
            "SELECT token,kind,created_at,last_seen,expires,ip,agent FROM sessions
             WHERE user_id=?1 AND expires>?2 ORDER BY last_seen DESC",
        )?
        .query_map(params![user.id, now()], |r| {
            let token: String = r.get(0)?;
            Ok(serde_json::json!({
                "id": token.get(..16), "current": token == here, "kind": r.get::<_, String>(1)?,
                "created_at": r.get::<_, i64>(2)?, "last_seen": r.get::<_, i64>(3)?, "expires": r.get::<_, i64>(4)?,
                "ip": r.get::<_, String>(5)?, "agent": r.get::<_, String>(6)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(rows))
}

pub async fn revoke(State(app): State<Shared>, user: User, Path(id): Path<String>) -> Res<Json<()>> {
    app.db
        .lock()
        .unwrap()
        .execute("DELETE FROM sessions WHERE user_id=?1 AND substr(token,1,16)=?2", params![user.id, id])?;
    forget_tickets(&app, user.id);
    Ok(Json(()))
}

/// Les liens temporaires gardent les droits du moment de leur création.
pub fn forget_tickets(app: &Shared, user: i64) {
    app.tickets.lock().unwrap().retain(|_, v| v.2.id != user);
}
