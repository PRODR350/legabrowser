//! Packs voulus : une liste commune de noms et de liens notés à la main, le serveur dit lesquels sont
//! déjà partagés. Les liens sont seulement rangés : le serveur ne les ouvre et ne les lit jamais.

use crate::auth::User;
use crate::db::now;
use crate::dedup::same_name;
use crate::error::{bad, not_found, AppError, Res};
use crate::unpack::bare;
use crate::Shared;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

const LINK: usize = 2000;

#[derive(Deserialize)]
pub struct Wanted {
    name: String,
    #[serde(default)]
    link: String,
}

fn name_of(s: &str) -> Res<String> {
    let s: String = s.trim().chars().take(150).collect();
    if bare(&s).is_empty() {
        return Err(bad("Nom du pack requis"));
    }
    Ok(s)
}

/// Seules les adresses web : un `javascript:` ou un `file:` finirait cliqué.
fn link_of(s: &str) -> Res<String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(String::new());
    }
    let lower = s.to_ascii_lowercase();
    let host = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
    if s.len() > LINK || s.chars().any(|c| c.is_whitespace() || c.is_control()) || !host.is_some_and(|h| !h.is_empty() && !h.starts_with('/')) {
        return Err(bad("Lien invalide : une adresse commençant par http:// ou https://"));
    }
    Ok(s.to_string())
}

/// La liste commune, chaque entrée avec le pack partagé qui porte déjà ce nom : un pack privé ne
/// sert qu'à son propriétaire, il laisse la demande ouverte.
fn entries(c: &Connection, user: &User) -> rusqlite::Result<Vec<Value>> {
    let packs: Vec<(i64, String)> = c
        .prepare("SELECT p.id,p.name FROM packs p WHERE p.visibility='shared' AND EXISTS(SELECT 1 FROM samples s WHERE s.pack_id=p.id) ORDER BY p.id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    c.prepare(
        "SELECT w.id,w.name,w.link,w.created_at,w.user_id,u.username,w.claimed_by,k.username
         FROM wanted w JOIN users u ON u.id=w.user_id LEFT JOIN users k ON k.id=w.claimed_by ORDER BY w.id DESC",
    )?
    .query_map([], |r| {
        let name: String = r.get(1)?;
        let pack = packs.iter().find(|p| same_name(&p.1, &name)).map(|p| json!({ "id": p.0, "name": p.1 }));
        let mine = r.get::<_, i64>(4)? == user.id;
        Ok(json!({ "id": r.get::<_, i64>(0)?, "name": name, "link": r.get::<_, String>(2)?,
            "at": r.get::<_, i64>(3)?, "pack": pack, "by": r.get::<_, String>(5)?, "mine": mine,
            "removable": mine || user.is_admin,
            "claimed": r.get::<_, Option<String>>(7)?, "claimed_by_me": r.get::<_, Option<i64>>(6)? == Some(user.id) }))
    })?
    .collect()
}

fn insert(c: &Connection, user: &User, wanted: &Wanted) -> Res<i64> {
    let (name, link) = (name_of(&wanted.name)?, link_of(&wanted.link)?);
    let listed: Vec<(String, String)> = c
        .prepare("SELECT w.name,u.username FROM wanted w JOIN users u ON u.id=w.user_id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    if let Some((_, by)) = listed.iter().find(|n| same_name(&n.0, &name)) {
        return Err(bad(&format!("Ce pack est déjà dans la liste, ajouté par {by}")));
    }
    c.execute(
        "INSERT INTO wanted(user_id,name,link,created_at) VALUES(?1,?2,?3,?4)",
        params![user.id, name, link, now()],
    )?;
    Ok(c.last_insert_rowid())
}

/// Auteur et nom de qui s'en occupe ; erreur si la demande n'existe plus.
fn holder(c: &Connection, id: i64) -> Res<(i64, Option<String>)> {
    c.query_row(
        "SELECT w.user_id,k.username FROM wanted w LEFT JOIN users k ON k.id=w.claimed_by WHERE w.id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .ok_or_else(not_found)
}

fn remove(c: &Connection, user: &User, id: i64) -> Res<()> {
    if holder(c, id)?.0 != user.id && !user.is_admin {
        return Err(AppError(StatusCode::FORBIDDEN, "Seul son auteur ou un administrateur peut retirer cette demande".into()));
    }
    c.execute("DELETE FROM wanted WHERE id=?1", [id])?;
    Ok(())
}

/// « Je m'en occupe » : une seule personne à la fois, pour ne pas télécharger deux fois le même pack.
fn take(c: &Connection, user: &User, id: i64) -> Res<()> {
    let taken = c.execute(
        "UPDATE wanted SET claimed_by=?2 WHERE id=?1 AND (claimed_by IS NULL OR claimed_by=?2)",
        params![id, user.id],
    )?;
    if taken == 0 {
        let by = holder(c, id)?.1.unwrap_or_default();
        return Err(AppError(StatusCode::CONFLICT, format!("{by} s’en occupe déjà")));
    }
    Ok(())
}

fn release(c: &Connection, user: &User, id: i64) -> Res<()> {
    let freed = c.execute(
        "UPDATE wanted SET claimed_by=NULL WHERE id=?1 AND (claimed_by=?2 OR user_id=?2 OR ?3)",
        params![id, user.id, user.is_admin],
    )?;
    if freed == 0 {
        holder(c, id)?;
        return Err(AppError(StatusCode::FORBIDDEN, "Quelqu’un d’autre s’en occupe".into()));
    }
    Ok(())
}

pub async fn list(State(app): State<Shared>, user: User) -> Res<Json<Vec<Value>>> {
    let c = app.db.lock().unwrap();
    Ok(Json(entries(&c, &user)?))
}

pub async fn add(State(app): State<Shared>, user: User, Json(b): Json<Wanted>) -> Res<Json<Value>> {
    let c = app.db.lock().unwrap();
    Ok(Json(json!({ "id": insert(&c, &user, &b)? })))
}

pub async fn delete(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<()>> {
    remove(&app.db.lock().unwrap(), &user, id)?;
    Ok(Json(()))
}

pub async fn claim(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<()>> {
    // Sans pouvoir importer pour tout le monde, la demande resterait bloquée.
    user.need("upload")?;
    user.need("share")?;
    take(&app.db.lock().unwrap(), &user, id)?;
    Ok(Json(()))
}

pub async fn unclaim(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<()>> {
    release(&app.db.lock().unwrap(), &user, id)?;
    Ok(Json(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(name: &str, link: &str) -> Wanted {
        Wanted { name: name.into(), link: link.into() }
    }

    #[test]
    fn the_list_is_common_to_every_account() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute_batch(
            "INSERT INTO users(id,username,pass_hash,created_at) VALUES(1,'ana','x',0),(2,'bob','x',0),(3,'cleo','x',0);
             INSERT INTO packs(id,source,name,owner_id,visibility,created_at) VALUES
               (1,'up','Neon Drums',1,'shared',0),(2,'up','Secret Keys',1,'private',0),(3,'up','Vide',1,'shared',0);
             INSERT INTO samples(pack_id,root,rel_path,folder,filename,name,ext,size,mtime,added_at) VALUES
               (1,'up','1/a.wav','','a.wav','a','wav',1,0,0),(2,'up','2/b.wav','','b.wav','b','wav',1,0,0);",
        )
        .unwrap();
        let ana = User { id: 1, username: "ana".into(), ..Default::default() };
        let bob = User { id: 2, username: "bob".into(), ..Default::default() };
        let cleo = User { id: 3, username: "cleo".into(), ..Default::default() };
        let boss = User { id: 9, username: "boss".into(), is_admin: true, ..Default::default() };
        for name in ["neon_drums", "SECRET keys", "Vide", "Absent"] {
            insert(&c, &bob, &wanted(name, "")).ok().unwrap();
        }
        let present = |user: &User| -> Vec<(String, Option<i64>)> {
            entries(&c, user).unwrap().iter().map(|e| (e["name"].as_str().unwrap().into(), e["pack"]["id"].as_i64())).collect()
        };
        let expected = [("Absent", None), ("Vide", None), ("SECRET keys", None), ("neon_drums", Some(1))]
            .map(|(n, p)| (n.to_string(), p));
        assert_eq!(present(&bob), expected);
        assert_eq!(present(&ana), expected);
        assert!(insert(&c, &ana, &wanted("Neon-Drums", "")).is_err());

        let id = insert(&c, &bob, &wanted("Kit", "https://exemple.test/pack")).ok().unwrap();
        let seen = |user: &User| entries(&c, user).unwrap()[0].clone();
        assert_eq!((seen(&ana)["by"].as_str(), seen(&ana)["removable"].as_bool()), (Some("bob"), Some(false)));
        assert!(take(&c, &ana, id).is_ok());
        assert!(take(&c, &cleo, id).is_err());
        assert_eq!(seen(&cleo)["claimed"].as_str(), Some("ana"));
        assert_eq!(seen(&ana)["claimed_by_me"].as_bool(), Some(true));
        assert!(release(&c, &cleo, id).is_err());
        assert!(release(&c, &bob, id).is_ok());
        assert!(take(&c, &cleo, id).is_ok());
        c.execute("DELETE FROM users WHERE id=3", []).unwrap();
        assert!(seen(&bob)["claimed"].is_null());

        assert!(remove(&c, &ana, id).is_err());
        assert!(remove(&c, &boss, id).is_ok());
        assert!(take(&c, &ana, id).is_err());
    }

    #[test]
    fn only_web_links_are_kept() {
        for good in ["", "  http://exemple.test ", "HTTPS://exemple.test/a?b=1#c"] {
            assert_eq!(link_of(good).ok().unwrap(), good.trim());
        }
        for bad in ["javascript:alert(1)", "file:///c:/x", "exemple.test", "https://", "https:///x", "https://a b"] {
            assert!(link_of(bad).is_err(), "{bad}");
        }
        assert!(name_of(" -_ ").is_err());
    }
}
