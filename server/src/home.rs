//! Accueil : derniers packs, derniers projets et fil d'activité du serveur.

use crate::auth::User;
use crate::db::now;
use crate::error::Res;
use crate::projects;
use crate::search::Sql;
use crate::Shared;
use axum::extract::State;
use axum::Json;
use rusqlite::types::Value as Param;
use rusqlite::{params_from_iter, Connection, Row};
use serde_json::{json, Value};

const PACKS: usize = 12;
const PROJECTS: usize = 8;
const FEED: usize = 30;

const FROM: &str = "FROM samples s JOIN packs p ON p.id=s.pack_id LEFT JOIN users u ON u.id=p.owner_id";

/// Requête limitée à ce que voit l'utilisateur : `{vis}` y est remplacé par la condition.
/// Les paramètres de `before` précèdent la condition dans le texte, ceux de `after` la suivent.
fn rows(
    c: &Connection,
    user: &User,
    query: &str,
    before: &[i64],
    after: &[i64],
    map: impl FnMut(&Row) -> rusqlite::Result<Value>,
) -> rusqlite::Result<Vec<Value>> {
    let vis = Sql::visible(user);
    let query = query.replace("{vis}", &vis.where_sql());
    let params: Vec<Param> = before
        .iter()
        .map(|v| Param::from(*v))
        .chain(vis.params)
        .chain(after.iter().map(|v| Param::from(*v)))
        .collect();
    c.prepare(&query)?.query_map(params_from_iter(params), map)?.collect()
}

fn activity(c: &Connection, user: &User) -> rusqlite::Result<Vec<Value>> {
    // Une ligne par pack et par jour : un import de 500 fichiers ne fait qu'une entrée.
    let mut feed = rows(
        c,
        user,
        &format!(
            "SELECT MAX(s.added_at),IFNULL(w.username,u.username),p.id,p.name,COUNT(*),MIN(s.name) {FROM}
             LEFT JOIN users w ON w.id=s.added_by
             WHERE {{vis}} GROUP BY p.id, s.added_at/86400, IFNULL(s.added_by,p.owner_id) ORDER BY 1 DESC LIMIT {FEED}"
        ),
        &[],
        &[],
        |r| {
            Ok(json!({ "kind": "added", "at": r.get::<_, i64>(0)?, "user": r.get::<_, Option<String>>(1)?,
                "pack_id": r.get::<_, i64>(2)?, "pack": r.get::<_, String>(3)?,
                "count": r.get::<_, i64>(4)?, "name": r.get::<_, String>(5)? }))
        },
    )?;
    // Fichiers réécrits après leur arrivée ; les projets sont listés un par un.
    feed.extend(rows(
        c,
        user,
        &format!(
            "SELECT MAX(s.mtime),p.id,p.name,COUNT(*),MIN(s.name),MAX(s.family='project') {FROM}
             WHERE {{vis}} AND s.mtime>s.added_at+120
             GROUP BY p.id, s.mtime/86400, CASE WHEN s.family='project' THEN s.id ELSE 0 END
             ORDER BY 1 DESC LIMIT {FEED}"
        ),
        &[],
        &[],
        |r| {
            Ok(json!({ "kind": "changed", "at": r.get::<_, i64>(0)?, "pack_id": r.get::<_, i64>(1)?,
                "pack": r.get::<_, String>(2)?, "count": r.get::<_, i64>(3)?, "name": r.get::<_, String>(4)?,
                "project": r.get::<_, bool>(5)? }))
        },
    )?);
    feed.extend(rows(
        c,
        user,
        "SELECT MAX(m.updated_at),w.username,IFNULL(a.username,''),m.state,COUNT(*),MIN(s.name)
         FROM project_meta m JOIN samples s ON s.id=m.sample_id JOIN packs p ON p.id=s.pack_id
         LEFT JOIN users w ON w.id=m.updated_by LEFT JOIN users a ON a.username=m.artist
         WHERE {vis} AND (a.id IS NOT NULL OR m.state<>'')
         GROUP BY m.updated_by, m.updated_at/60, a.id, m.state ORDER BY 1 DESC LIMIT 30",
        &[],
        &[],
        |r| {
            Ok(json!({ "kind": "classified", "at": r.get::<_, i64>(0)?, "user": r.get::<_, Option<String>>(1)?,
                "artist": r.get::<_, String>(2)?, "state": r.get::<_, String>(3)?,
                "count": r.get::<_, i64>(4)?, "name": r.get::<_, String>(5)? }))
        },
    )?);
    feed.extend(rows(
        c,
        user,
        "SELECT MAX(i.added_at),w.username,k.id,k.name,COUNT(*),MIN(s.name)
         FROM collection_items i JOIN collections k ON k.id=i.collection_id JOIN users w ON w.id=k.user_id
         JOIN samples s ON s.id=i.sample_id JOIN packs p ON p.id=s.pack_id
         WHERE {vis} AND (k.shared=1 OR k.user_id=?)
         GROUP BY k.id, i.added_at/86400 ORDER BY 1 DESC LIMIT 30",
        &[],
        &[user.id],
        |r| {
            Ok(json!({ "kind": "collected", "at": r.get::<_, i64>(0)?, "user": r.get::<_, String>(1)?,
                "collection_id": r.get::<_, i64>(2)?, "collection": r.get::<_, String>(3)?,
                "count": r.get::<_, i64>(4)?, "name": r.get::<_, String>(5)? }))
        },
    )?);
    feed.sort_by_key(|e| std::cmp::Reverse(e["at"].as_i64()));
    feed.truncate(FEED);
    Ok(feed)
}

fn overview(c: &Connection, user: &User) -> rusqlite::Result<Value> {
    let stats = rows(
        c,
        user,
        &format!("SELECT COUNT(*),COUNT(DISTINCT p.id),IFNULL(SUM(s.added_at>=?),0),IFNULL(SUM(s.family='project'),0) {FROM} WHERE {{vis}}"),
        &[now() - 7 * 86400],
        &[],
        |r| {
            Ok(json!({ "files": r.get::<_, i64>(0)?, "packs": r.get::<_, i64>(1)?,
                "week": r.get::<_, i64>(2)?, "projects": r.get::<_, i64>(3)? }))
        },
    )?;
    // À l'heure près, puis la date des fichiers départage : une première analyse ajoute tout d'un coup.
    let packs = rows(
        c,
        user,
        &format!(
            "SELECT p.id,p.name,p.source,u.username,p.created_at,p.cover<>'',COUNT(*),
             CASE WHEN p.genre<>'' THEN p.genre ELSE IFNULL((SELECT g.genre FROM samples g WHERE g.pack_id=p.id AND g.genre<>''
               GROUP BY g.genre ORDER BY COUNT(*) DESC LIMIT 1),'') END {FROM}
             WHERE {{vis}} GROUP BY p.id ORDER BY p.created_at/3600 DESC, MAX(s.mtime) DESC, p.id DESC LIMIT {PACKS}"
        ),
        &[],
        &[],
        |r| {
            Ok(json!({ "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "source": r.get::<_, String>(2)?,
                "owner": r.get::<_, Option<String>>(3)?, "at": r.get::<_, i64>(4)?,
                "cover": r.get::<_, bool>(5)?, "count": r.get::<_, i64>(6)?, "genre": r.get::<_, String>(7)? }))
        },
    )?;
    let latest = rows(
        c,
        user,
        &format!(
            "SELECT s.id,s.added_at {FROM} WHERE {{vis}} AND s.family='project'
             ORDER BY s.added_at/3600 DESC, s.mtime DESC, s.id DESC LIMIT {PROJECTS}"
        ),
        &[],
        &[],
        |r| Ok(json!([r.get::<_, i64>(0)?, r.get::<_, i64>(1)?])),
    )?;
    let ids: Vec<i64> = latest.iter().filter_map(|v| v[0].as_i64()).collect();
    let (recent, wip) = projects::recent(c, user, &ids)?;
    let recent: Vec<Value> = recent
        .into_iter()
        .zip(&latest)
        .map(|(project, entry)| {
            let mut v = json!(project);
            v["added_at"] = entry[1].clone();
            v
        })
        .collect();
    let mut stats = stats.into_iter().next().unwrap_or_default();
    stats["wip"] = json!(wip);
    Ok(json!({ "stats": stats, "packs": packs, "projects": recent, "activity": activity(c, user)? }))
}

pub async fn get(State(app): State<Shared>, user: User) -> Res<Json<Value>> {
    let c = app.db.lock().unwrap();
    Ok(Json(overview(&c, &user)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn overview_hides_private_packs_and_collections() {
        let c = crate::db::open(Path::new(":memory:")).unwrap();
        c.execute_batch(
            "INSERT INTO users(id,username,pass_hash,created_at) VALUES(1,'ana','x',0),(2,'bob','x',0);
             INSERT INTO packs(id,source,name,owner_id,visibility,created_at) VALUES
               (1,'up','Ouvert',1,'shared',1000),(2,'up','Secret',1,'private',2000);
             INSERT INTO samples(id,pack_id,root,rel_path,folder,filename,name,ext,size,mtime,added_at,family) VALUES
               (1,1,'up','1/a.flp','','a.flp','Nova - A','flp',1,9000,1000,'project'),
               (2,1,'up','1/b.wav','','b.wav','b','wav',1,900,1000,'audio'),
               (3,2,'up','2/c.flp','','c.flp','c','flp',1,2000,2000,'project');
             INSERT INTO project_meta VALUES(1,'','wip',2,5000),(3,'ana','done',1,6000);
             INSERT INTO collections(id,user_id,name,shared,created_at) VALUES(1,1,'À moi',0,0),(2,1,'Pour tous',1,0);
             INSERT INTO collection_items VALUES(1,2,7000),(2,2,8000),(2,3,8500);",
        )
        .unwrap();
        let bob = User { id: 2, username: "bob".into(), is_admin: false, ..Default::default() };
        let seen = overview(&c, &bob).unwrap();
        assert_eq!(seen["stats"], json!({ "files": 2, "packs": 1, "week": 0, "projects": 1, "wip": 1 }));
        assert_eq!(seen["packs"].as_array().unwrap().len(), 1);
        assert_eq!(seen["projects"][0]["name"], "Nova - A");
        assert_eq!(seen["projects"][0]["added_at"], 1000);
        let kinds: Vec<(&str, i64)> = seen["activity"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["kind"].as_str().unwrap(), e["at"].as_i64().unwrap()))
            .collect();
        assert_eq!(kinds, [("changed", 9000), ("collected", 8000), ("classified", 5000), ("added", 1000)]);
        assert_eq!(seen["activity"][1]["count"], 1);

        let ana = User { id: 1, username: "ana".into(), is_admin: false, ..Default::default() };
        assert_eq!(overview(&c, &ana).unwrap()["stats"]["files"], 3);
    }
}
