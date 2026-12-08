//! Lecture, téléchargement, édition et favoris.

use crate::storage;
use crate::auth::{random_token, User};
use crate::db::now;
use crate::error::{bad, forbidden, not_found, Res};
use crate::policy::audit;
use crate::{analyze, formats, meta, scan, search, Shared};
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderValue};
use axum::response::Response;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use std::path::PathBuf;
use tower::ServiceExt;
use tower_http::services::ServeFile;

const TICKET_SECONDS: i64 = 600;

pub fn attachment(filename: &str) -> HeaderValue {
    let encoded: String = filename
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    HeaderValue::from_str(&format!("attachment; filename*=UTF-8''{encoded}"))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

pub async fn serve(path: PathBuf, req: Request) -> Res<Response> {
    if !path.is_file() {
        return Err(not_found());
    }
    match ServeFile::new(path).oneshot(req).await {
        Ok(r) => Ok(r.map(Body::new)),
        Err(e) => match e {},
    }
}

fn locate(app: &Shared, user: &User, id: i64) -> Res<(PathBuf, search::Sample)> {
    let s = search::one(&app.db.lock().unwrap(), user, id)?;
    Ok((storage::file_path(app, &s.root, &s.rel_path), s))
}

/// Une écoute n'a besoin ni de la forme d'onde, ni des tags et autres métadonnées
/// de la fiche complète. La visibilité est vérifiée dans la même requête.
fn audio_file(app: &Shared, user: &User, id: i64) -> Res<(PathBuf, i64, i64)> {
    let (root, rel, size, playable): (String, String, i64, i64) = app.db.lock().unwrap().query_row(
        "SELECT s.root,s.rel_path,s.size,s.playable FROM samples s JOIN packs p ON p.id=s.pack_id
         WHERE s.id=?1 AND s.family='audio' AND (p.visibility='shared' OR p.owner_id=?2 OR ?3)",
        params![id, user.id, user.is_admin],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    ).optional()?.ok_or_else(not_found)?;
    Ok((storage::file_path(app, &root, &rel), size, playable))
}

#[derive(Deserialize)]
pub struct AudioQuery {
    #[serde(default)]
    preview: Option<String>,
    /// Version du fichier dans l'adresse (sa taille) : la réponse peut alors rester en cache.
    #[serde(default)]
    v: Option<String>,
    /// Le navigateur n'a pas su lire le fichier : il en faut une version convertie.
    #[serde(default)]
    repair: Option<String>,
}

fn playable(app: &Shared, id: i64) -> Res<i64> {
    Ok(app.db.lock().unwrap().query_row("SELECT playable FROM samples WHERE id=?1", [id], |r| r.get(0))?)
}

async fn copy_of(app: &Shared, id: i64, size: i64, src: PathBuf) -> Res<PathBuf> {
    if !src.is_file() {
        return Err(not_found());
    }
    let dir = app.cfg.data_dir.join("preview");
    tokio::task::spawn_blocking(move || analyze::playable_copy(&dir, id, size, &src))
        .await?
        .map_err(|e| bad(format!("Aucun son lisible dans ce fichier ({e})")))
}

/// Fichier à remettre : l'original, ou sa copie réparée quand il est illisible.
async fn delivered(app: &Shared, s: &search::Sample, path: PathBuf) -> Res<(PathBuf, String)> {
    if s.family != "audio" || playable(app, s.id)? != 2 {
        return Ok((path, s.filename.clone()));
    }
    let stem = s.filename.rsplit_once('.').map_or(s.filename.as_str(), |x| x.0);
    Ok((copy_of(app, s.id, s.size, path).await?, format!("{stem}.wav")))
}

pub async fn audio(
    State(app): State<Shared>,
    user: User,
    Path(id): Path<i64>,
    Query(q): Query<AudioQuery>,
    req: Request,
) -> Res<Response> {
    let (mut path, size, state) = audio_file(&app, &user, id)?;
    if !path.is_file() {
        app.db.lock().unwrap().execute("UPDATE samples SET missing=1 WHERE id=?1", [id])?;
        return Err(not_found());
    }
    if q.repair.is_some() && state == 0 {
        path = copy_of(&app, id, size, path).await?;
        app.db.lock().unwrap().execute("UPDATE samples SET playable=1 WHERE id=?1", [id])?;
    } else if state == 2 || (q.preview.is_some() && (state == 1 || analyze::needs_conversion(&path))) {
        path = copy_of(&app, id, size, path).await?;
    }
    let mut r = serve(path, req).await?;
    if q.v.is_some() && r.status().is_success() {
        r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=604800"));
    }
    Ok(r)
}

/// Liste le contenu d'une archive ZIP sans l'extraire.
pub async fn contents(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<serde_json::Value>> {
    let (path, s) = locate(&app, &user, id)?;
    if s.ext != "zip" {
        return Err(not_found());
    }
    let (entries, total) = tokio::task::spawn_blocking(move || formats::zip_entries(&path))
        .await?
        .map_err(|e| bad(format!("ZIP illisible : {e}")))?;
    let entries: Vec<_> = entries.into_iter().map(|(name, size)| serde_json::json!({ "name": name, "size": size })).collect();
    Ok(Json(serde_json::json!({ "total": total, "entries": entries })))
}

pub async fn notes(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<formats::Score>> {
    let (path, s) = locate(&app, &user, id)?;
    if s.family != "midi" {
        return Err(not_found());
    }
    let score = tokio::task::spawn_blocking(move || formats::score(&path))
        .await?
        .map_err(|_| not_found())?;
    score.map(Json).ok_or_else(|| bad("Aucune note MIDI lisible dans ce fichier"))
}

fn count_download(app: &Shared, id: i64) -> Res<()> {
    app.db.lock().unwrap().execute("UPDATE samples SET downloads=downloads+1 WHERE id=?1", [id])?;
    Ok(())
}

pub fn note_download(app: &Shared, user: &User, what: &str) {
    if app.policy().audit_downloads {
        audit(app, Some((user.id, &user.username)), "download", what, "");
    }
}

#[derive(Deserialize)]
pub struct Download {
    /// Copie automatique vers l'onglet FL : elle ne compte pas dans la popularité.
    #[serde(default)]
    sync: u8,
}

pub async fn download(
    State(app): State<Shared>,
    user: User,
    Path(id): Path<i64>,
    Query(d): Query<Download>,
    req: Request,
) -> Res<Response> {
    user.need("download")?;
    let (path, s) = locate(&app, &user, id)?;
    if d.sync == 0 {
        count_download(&app, id)?;
        note_download(&app, &user, &s.filename);
    }
    let (path, filename) = delivered(&app, &s, path).await?;
    let mut r = serve(path, req).await?;
    r.headers_mut().insert(header::CONTENT_DISPOSITION, attachment(&filename));
    Ok(r)
}

/// Lien temporaire utilisé par l'application de bureau, qui n'a pas le cookie de session.
pub async fn ticket(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<serde_json::Value>> {
    user.need("download")?;
    let (path, s) = locate(&app, &user, id)?;
    let (mut filename, mut root, mut rel, mut size) = (s.filename.clone(), s.root.clone(), s.rel_path.clone(), s.size);
    let (copy, served) = delivered(&app, &s, path.clone()).await?;
    if copy != path {
        // L'application Windows doit chercher la copie réparée, pas l'original du dossier lié.
        rel = format!("{}{served}", rel.strip_suffix(&filename).unwrap_or(""));
        size = std::fs::metadata(&copy)?.len() as _;
        filename = served;
        root = "up".into();
    }
    let token = random_token();
    let mut t = app.tickets.lock().unwrap();
    t.retain(|_, v| v.1 > now());
    t.insert(token.clone(), (id, now() + TICKET_SECONDS, user));
    Ok(Json(serde_json::json!({
        "id": id, "ticket": token, "filename": filename, "root": root,
        "rel_path": rel, "pack": s.pack, "size": size,
    })))
}

pub async fn redeem(State(app): State<Shared>, Path(token): Path<String>, req: Request) -> Res<Response> {
    let (id, user) = app
        .tickets
        .lock()
        .unwrap()
        .get(&token)
        .filter(|v| v.1 > now())
        .map(|v| (v.0, v.2.clone()))
        .ok_or_else(not_found)?;
    user.need("download")?;
    let (path, s) = locate(&app, &user, id)?;
    count_download(&app, id)?;
    note_download(&app, &user, &s.filename);
    let (path, filename) = delivered(&app, &s, path).await?;
    let mut r = serve(path, req).await?;
    r.headers_mut().insert(header::CONTENT_DISPOSITION, attachment(&filename));
    Ok(r)
}

#[derive(Deserialize)]
pub struct Edit {
    bpm: Option<String>,
    key: Option<String>,
    category: Option<String>,
    kind: Option<String>,
    tags: Option<Vec<String>>,
    plugins: Option<Vec<String>>,
}

pub async fn edit(
    State(app): State<Shared>,
    user: User,
    Path(id): Path<i64>,
    Json(e): Json<Edit>,
) -> Res<Json<search::Sample>> {
    let c = app.db.lock().unwrap();
    if !search::one(&c, &user, id)?.editable {
        return Err(forbidden());
    }
    if let Some(v) = e.bpm {
        let bpm = match v.trim() {
            "" => None,
            v => Some(
                v.replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|b| (20.0..=400.0).contains(b))
                    .ok_or_else(|| bad("BPM invalide"))?,
            ),
        };
        c.execute("UPDATE samples SET bpm=?2, bpm_src='user' WHERE id=?1", params![id, bpm])?;
    }
    if let Some(v) = e.key {
        let key = match v.trim() {
            "" => None,
            v => Some(meta::parse_user_key(v).ok_or_else(|| bad("Tonalité invalide (ex : Am, F#, Bbmaj)"))?),
        };
        c.execute(
            "UPDATE samples SET key_note=?2, key_mode=?3, key_src='user' WHERE id=?1",
            params![id, key.map(|k| k.0), key.map(|k| if k.1 == Some(true) { "min" } else { "maj" })],
        )?;
    }
    if let Some(v) = e.category.map(|v| v.trim().to_lowercase()).filter(|v| !v.is_empty()) {
        c.execute("UPDATE samples SET category=?2, category_src='user' WHERE id=?1", params![id, v])?;
    }
    if let Some(v) = e.kind.filter(|v| v == "loop" || v == "oneshot") {
        c.execute("UPDATE samples SET kind=?2, kind_src='user' WHERE id=?1", params![id, v])?;
    }
    if let Some(tags) = e.tags {
        let tags: Vec<String> = tags
            .iter()
            .map(|t| t.trim().to_lowercase().replace(',', " "))
            .filter(|t| !t.is_empty() && t.len() <= 60)
            .take(30)
            .collect();
        let tags = if tags.is_empty() { String::new() } else { format!(",{},", tags.join(",")) };
        c.execute("UPDATE samples SET tags=?2, tags_src='user' WHERE id=?1", params![id, tags])?;
    }
    if let Some(plugins) = e.plugins {
        let plugins: Vec<&str> = plugins.iter().map(String::as_str).take(60).collect();
        c.execute("UPDATE samples SET plugins=?2, plugins_src='user' WHERE id=?1", params![id, scan::plugin_list(&plugins)])?;
    }
    Ok(Json(search::one(&c, &user, id)?))
}

pub async fn favorite(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<()>> {
    let c = app.db.lock().unwrap();
    search::one(&c, &user, id)?;
    c.execute("INSERT OR IGNORE INTO favorites(user_id,sample_id) VALUES(?1,?2)", params![user.id, id])?;
    Ok(Json(()))
}

pub async fn unfavorite(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<()>> {
    app.db
        .lock()
        .unwrap()
        .execute("DELETE FROM favorites WHERE user_id=?1 AND sample_id=?2", params![user.id, id])?;
    Ok(Json(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, Config};
    use axum::http::StatusCode;
    use std::sync::Arc;

    #[test]
    fn audio_lookup_respects_pack_visibility_and_file_family() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute_batch(
            "INSERT INTO users(id,username,pass_hash,created_at) VALUES(1,'owner','x',0),(2,'visitor','x',0);
             INSERT INTO packs(id,source,name,owner_id,visibility,created_at) VALUES(1,'lib','Private',1,'private',0);
             INSERT INTO samples(id,pack_id,root,rel_path,folder,filename,name,ext,size,mtime,added_at,family)
               VALUES(1,1,'lib','Private/kick.wav','Private','kick.wav','kick','wav',123,0,0,'audio'),
                     (2,1,'lib','Private/song.flp','Private','song.flp','song','flp',456,0,0,'project');",
        ).unwrap();
        let app = Arc::new(App::new(Config {
            library_dir: PathBuf::from("library"), data_dir: PathBuf::from("data"),
            allow_registration: false, secure_cookie: false, max_upload: 0, ignore_ip_rules: false,
        }, c));
        let owner = User { id: 1, username: "owner".into(), ..Default::default() };
        let visitor = User { id: 2, username: "visitor".into(), ..Default::default() };
        assert_eq!(audio_file(&app, &visitor, 1).err().unwrap().0, StatusCode::NOT_FOUND);
        assert_eq!(audio_file(&app, &owner, 2).err().unwrap().0, StatusCode::NOT_FOUND);
        let (path, size, state) = audio_file(&app, &owner, 1).unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!(path, PathBuf::from("library/Private/kick.wav"));
        assert_eq!((size, state), (123, 0));
    }
}
