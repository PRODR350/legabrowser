//! Collections et recherches enregistrées.

use crate::auth::User;
use crate::db::now;
use crate::error::{bad, forbidden, not_found, Res};
use crate::search;
use crate::Shared;
use axum::extract::{Path, Request, State};
use axum::response::Response;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

fn name_of(s: &str) -> Res<String> {
    let s: String = s.trim().chars().take(80).collect();
    if s.is_empty() {
        return Err(bad("Nom requis"));
    }
    Ok(s)
}

fn owned(app: &Shared, user: &User, id: i64) -> Res<()> {
    let owner: Option<i64> = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT user_id FROM collections WHERE id=?1", [id], |r| r.get(0))
        .optional()?;
    match owner {
        None => Err(not_found()),
        Some(o) if o == user.id => Ok(()),
        Some(_) => Err(forbidden()),
    }
}

pub async fn list(State(app): State<Shared>, user: User) -> Res<Json<Vec<Value>>> {
    let c = app.db.lock().unwrap();
    let rows = c
        .prepare(
            "SELECT c.id,c.name,c.shared,u.username,c.user_id,
                    (SELECT COUNT(*) FROM collection_items i WHERE i.collection_id=c.id)
             FROM collections c JOIN users u ON u.id=c.user_id
             WHERE c.user_id=?1 OR c.shared=1 ORDER BY c.user_id<>?1, c.name COLLATE NOCASE",
        )?
        .query_map([user.id], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "shared": r.get::<_, bool>(2)?,
                "owner": r.get::<_, String>(3)?, "mine": r.get::<_, i64>(4)? == user.id,
                "count": r.get::<_, i64>(5)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct Collection {
    name: Option<String>,
    shared: Option<bool>,
}

pub async fn create(State(app): State<Shared>, user: User, Json(b): Json<Collection>) -> Res<Json<Value>> {
    let name = name_of(b.name.as_deref().unwrap_or(""))?;
    if b.shared == Some(true) {
        user.need("share")?;
    }
    let c = app.db.lock().unwrap();
    c.execute(
        "INSERT INTO collections(user_id,name,shared,created_at) VALUES(?1,?2,?3,?4)",
        params![user.id, name, b.shared.unwrap_or(false), now()],
    )?;
    Ok(Json(json!({ "id": c.last_insert_rowid() })))
}

pub async fn update(State(app): State<Shared>, user: User, Path(id): Path<i64>, Json(b): Json<Collection>) -> Res<Json<()>> {
    owned(&app, &user, id)?;
    if b.shared == Some(true) {
        user.need("share")?;
    }
    let c = app.db.lock().unwrap();
    if let Some(n) = b.name {
        c.execute("UPDATE collections SET name=?2 WHERE id=?1", params![id, name_of(&n)?])?;
    }
    if let Some(s) = b.shared {
        c.execute("UPDATE collections SET shared=?2 WHERE id=?1", params![id, s])?;
    }
    Ok(Json(()))
}

pub async fn delete(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<()>> {
    owned(&app, &user, id)?;
    app.db.lock().unwrap().execute("DELETE FROM collections WHERE id=?1", [id])?;
    Ok(Json(()))
}

pub async fn add(State(app): State<Shared>, user: User, Path((id, sample)): Path<(i64, i64)>) -> Res<Json<()>> {
    owned(&app, &user, id)?;
    let c = app.db.lock().unwrap();
    search::one(&c, &user, sample)?;
    c.execute(
        "INSERT OR IGNORE INTO collection_items(collection_id,sample_id,added_at) VALUES(?1,?2,?3)",
        params![id, sample, now()],
    )?;
    Ok(Json(()))
}

pub async fn remove(State(app): State<Shared>, user: User, Path((id, sample)): Path<(i64, i64)>) -> Res<Json<()>> {
    owned(&app, &user, id)?;
    app.db
        .lock()
        .unwrap()
        .execute("DELETE FROM collection_items WHERE collection_id=?1 AND sample_id=?2", params![id, sample])?;
    Ok(Json(()))
}

pub async fn zip(State(app): State<Shared>, user: User, Path(id): Path<i64>, req: Request) -> Res<Response> {
    let name: String = app
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT name FROM collections WHERE id=?1 AND (user_id=?2 OR shared=1)",
            params![id, user.id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(not_found)?;
    let clause = "s.id IN (SELECT sample_id FROM collection_items WHERE collection_id=?)";
    crate::packs::send_zip(&app, &user, &name, clause, id, None, req).await
}

pub async fn searches(State(app): State<Shared>, user: User) -> Res<Json<Vec<Value>>> {
    let c = app.db.lock().unwrap();
    let rows = c
        .prepare("SELECT id,name,query FROM saved_searches WHERE user_id=?1 ORDER BY name COLLATE NOCASE")?
        .query_map([user.id], |r| {
            Ok(json!({ "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "query": r.get::<_, String>(2)? }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct SavedSearch {
    name: String,
    query: String,
}

pub async fn save_search(State(app): State<Shared>, user: User, Json(b): Json<SavedSearch>) -> Res<Json<()>> {
    if b.query.len() > 4000 {
        return Err(bad("Recherche trop longue"));
    }
    app.db.lock().unwrap().execute(
        "INSERT INTO saved_searches(user_id,name,query,created_at) VALUES(?1,?2,?3,?4)",
        params![user.id, name_of(&b.name)?, b.query, now()],
    )?;
    Ok(Json(()))
}

pub async fn delete_search(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<()>> {
    app.db
        .lock()
        .unwrap()
        .execute("DELETE FROM saved_searches WHERE id=?1 AND user_id=?2", params![id, user.id])?;
    Ok(Json(()))
}
