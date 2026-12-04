//! Packs voulus : chaque compte note à la main des noms et des liens, le serveur dit lesquels il a
//! déjà. Les liens sont seulement rangés : le serveur ne les ouvre et ne les lit jamais.

use crate::auth::User;
use crate::db::now;
use crate::dedup::same_name;
use crate::error::{bad, not_found, Res};
use crate::search::Sql;
use crate::unpack::bare;
use crate::Shared;
use axum::extract::{Path, State};
use axum::Json;
use rusqlite::{params, params_from_iter, Connection};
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

/// La liste du compte, chaque entrée avec le pack visible qui porte déjà ce nom, le sien d'abord.
fn entries(c: &Connection, user: &User) -> rusqlite::Result<Vec<Value>> {
    let vis = Sql::visible(user);
    let query = format!(
        "SELECT p.id,p.name,p.owner_id FROM packs p
         WHERE ({}) AND EXISTS(SELECT 1 FROM samples s WHERE s.pack_id=p.id) ORDER BY p.id",
        vis.where_sql()
    );
    let mut packs: Vec<(i64, String, Option<i64>)> = c
        .prepare(&query)?
        .query_map(params_from_iter(vis.params), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    packs.sort_by_key(|p| p.2 != Some(user.id));
    c.prepare("SELECT id,name,link,created_at FROM wanted WHERE user_id=?1 ORDER BY id DESC")?
        .query_map([user.id], |r| {
            let name: String = r.get(1)?;
            let pack = packs.iter().find(|p| same_name(&p.1, &name)).map(|p| json!({ "id": p.0, "name": p.1 }));
            Ok(json!({ "id": r.get::<_, i64>(0)?, "name": name, "link": r.get::<_, String>(2)?,
                "at": r.get::<_, i64>(3)?, "pack": pack }))
        })?
        .collect()
}

fn insert(c: &Connection, user: &User, wanted: &Wanted) -> Res<i64> {
    let (name, link) = (name_of(&wanted.name)?, link_of(&wanted.link)?);
    let listed: Vec<String> = c
        .prepare("SELECT name FROM wanted WHERE user_id=?1")?
        .query_map([user.id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if listed.iter().any(|n| same_name(n, &name)) {
        return Err(bad("Ce pack est déjà dans ta liste"));
    }
    c.execute(
        "INSERT INTO wanted(user_id,name,link,created_at) VALUES(?1,?2,?3,?4)",
        params![user.id, name, link, now()],
    )?;
    Ok(c.last_insert_rowid())
}

fn remove(c: &Connection, user: &User, id: i64) -> Res<()> {
    // Chaque liste est personnelle : celle d'un autre compte n'existe pas, même pour l'admin.
    if c.execute("DELETE FROM wanted WHERE id=?1 AND user_id=?2", params![id, user.id])? == 0 {
        return Err(not_found());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(name: &str, link: &str) -> Wanted {
        Wanted { name: name.into(), link: link.into() }
    }

    #[test]
    fn only_visible_packs_count_as_present() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute_batch(
            "INSERT INTO users(id,username,pass_hash,created_at) VALUES(1,'ana','x',0),(2,'bob','x',0);
             INSERT INTO packs(id,source,name,owner_id,visibility,created_at) VALUES
               (1,'up','Neon Drums',1,'shared',0),(2,'up','Secret Keys',1,'private',0),(3,'up','Vide',1,'shared',0);
             INSERT INTO samples(pack_id,root,rel_path,folder,filename,name,ext,size,mtime,added_at) VALUES
               (1,'up','1/a.wav','','a.wav','a','wav',1,0,0),(2,'up','2/b.wav','','b.wav','b','wav',1,0,0);",
        )
        .unwrap();
        let ana = User { id: 1, username: "ana".into(), is_admin: false };
        let bob = User { id: 2, username: "bob".into(), is_admin: false };
        for name in ["neon_drums", "SECRET keys", "Vide", "Absent"] {
            insert(&c, &bob, &wanted(name, "")).ok().unwrap();
        }
        let present = |user: &User| -> Vec<(String, Option<i64>)> {
            entries(&c, user).unwrap().iter().map(|e| (e["name"].as_str().unwrap().into(), e["pack"]["id"].as_i64())).collect()
        };
        let expected = [("Absent", None), ("Vide", None), ("SECRET keys", None), ("neon_drums", Some(1))];
        assert_eq!(present(&bob), expected.map(|(n, p)| (n.to_string(), p)));
        assert!(present(&ana).is_empty());

        assert!(insert(&c, &bob, &wanted("Neon-Drums", "")).is_err());
        let id = insert(&c, &ana, &wanted("Neon-Drums", "https://exemple.test/pack")).ok().unwrap();
        assert!(remove(&c, &bob, id).is_err());
        assert!(remove(&c, &ana, id).is_ok());
        assert!(present(&ana).is_empty());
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
