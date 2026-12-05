//! Photo de profil : chaque compte choisit la sienne, la page l'a déjà recadrée et réduite.

use crate::auth::User;
use crate::error::{bad, not_found, Res};
use crate::Shared;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub const LIMIT: usize = 512 * 1024;

/// Le type se lit dans le contenu, jamais dans ce qu'annonce le client. Pas de SVG : il porterait du script.
fn mime(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP".as_slice()) {
        Some("image/webp")
    } else {
        None
    }
}

/// Pseudo → adresse de la photo, qui change avec l'image pour que le navigateur la garde en cache.
pub async fn list(State(app): State<Shared>, _: User) -> Res<Json<Value>> {
    let c = app.db.lock().unwrap();
    let rows = c
        .prepare("SELECT u.username,u.id,a.version FROM avatars a JOIN users u ON u.id=a.user_id")?
        .query_map([], |r| {
            let url = format!("/api/avatars/{}?v={}", r.get::<_, i64>(1)?, r.get::<_, String>(2)?);
            Ok((r.get::<_, String>(0)?, Value::String(url)))
        })?
        .collect::<Result<Map<_, _>, _>>()?;
    Ok(Json(Value::Object(rows)))
}

pub async fn image(State(app): State<Shared>, _: User, Path(id): Path<i64>) -> Res<impl IntoResponse> {
    let (kind, data): (String, Vec<u8>) = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT mime,data FROM avatars WHERE user_id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(not_found)?;
    Ok(([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "private, max-age=31536000, immutable".into())], data))
}

pub async fn save(State(app): State<Shared>, user: User, data: Bytes) -> Res<Json<()>> {
    let kind = mime(&data).ok_or_else(|| bad("Photo : image JPEG, PNG ou WebP attendue"))?;
    let version = format!("{:x}", Sha256::digest(&data))[..12].to_string();
    app.db.lock().unwrap().execute(
        "INSERT INTO avatars(user_id,mime,data,version) VALUES(?1,?2,?3,?4)
         ON CONFLICT(user_id) DO UPDATE SET mime=?2, data=?3, version=?4",
        params![user.id, kind, &data[..], version],
    )?;
    Ok(Json(()))
}

pub async fn remove(State(app): State<Shared>, user: User) -> Res<Json<()>> {
    app.db.lock().unwrap().execute("DELETE FROM avatars WHERE user_id=?1", [user.id])?;
    Ok(Json(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_pictures_are_accepted() {
        assert_eq!(mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(mime(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(mime(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(mime(b"RIFF\0\0\0\0WAVEfmt "), None);
        assert_eq!(mime(b"<svg onload=alert(1)>"), None);
    }
}
