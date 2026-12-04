//! Packs partagés : liste, import (fichiers, dossiers, ZIP), export ZIP.

use crate::auth::{random_token, User};
use crate::covers;
use crate::db::now;
use crate::error::{bad, forbidden, not_found, AppError, Res};
use crate::samples::{attachment, serve};
use crate::scan::{self, Found};
use crate::search::Sql;
use crate::Shared;
use axum::extract::{Multipart, Path, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, OptionalExtension};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path as FsPath, PathBuf};
use tokio::io::AsyncWriteExt;

const MAX_ENTRIES: usize = 20_000;

/// Nom sûr pour Windows et Linux.
fn clean_component(s: &str) -> Option<String> {
    let s: String = s
        .chars()
        .map(|c| if c.is_control() || "<>:\"|?*\\/".contains(c) { '_' } else { c })
        .collect();
    let s = s.trim().trim_end_matches(['.', ' ']);
    if s.is_empty() || s.starts_with('.') || s == "__MACOSX" {
        return None;
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    let s: String = s.chars().take(150).collect();
    Some(if reserved { format!("_{s}") } else { s })
}

fn clean_path(raw: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in raw.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        out.push(clean_component(part)?);
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn unique(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|i| path.with_file_name(format!("{stem} ({i}){ext}")))
        .find(|p| !p.exists())
        .unwrap()
}

fn extract(zip: &FsPath, dest: &FsPath, mut budget: u64) -> anyhow::Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(zip)?)?;
    anyhow::ensure!(archive.len() <= MAX_ENTRIES, "archive trop grande");
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if !entry.is_file() {
            continue;
        }
        let Some(rel) = clean_path(entry.name()) else { continue };
        if !scan::is_indexed(&rel) && !covers::is_image(&rel) {
            continue;
        }
        let target = unique(dest.join(rel));
        std::fs::create_dir_all(target.parent().unwrap())?;
        let written = std::io::copy(&mut (&mut entry).take(budget + 1), &mut File::create(&target)?)?;
        anyhow::ensure!(written <= budget, "archive trop volumineuse une fois décompressée");
        budget -= written;
    }
    Ok(())
}

fn list_files(dir: &FsPath, prefix: &str) -> Vec<Found> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && scan::is_indexed(e.path()))
        .filter_map(|e| {
            let rel = e.path().strip_prefix(dir).ok()?.to_string_lossy().replace('\\', "/");
            Some(Found { rel: format!("{prefix}/{rel}"), size: e.metadata().ok()?.len() as i64, mtime: now() })
        })
        .collect()
}

pub async fn list(State(app): State<Shared>, user: User) -> Res<Json<Vec<serde_json::Value>>> {
    let sql = Sql::visible(&user);
    let c = app.db.lock().unwrap();
    let rows = c
        .prepare(&format!(
            "SELECT p.id,p.name,p.description,p.genre,p.source,p.visibility,u.username,p.owner_id,
                    COUNT(s.id),IFNULL(SUM(s.size),0),p.created_at,p.cover<>'',
                    IFNULL(SUM(s.family='audio'),0),IFNULL(SUM(s.family='preset'),0)
             FROM packs p LEFT JOIN users u ON u.id=p.owner_id LEFT JOIN samples s ON s.pack_id=p.id
             WHERE {} GROUP BY p.id ORDER BY p.name COLLATE NOCASE",
            sql.where_sql()
        ))?
        .query_map(params_from_iter(sql.params), |r| {
            let owner: Option<i64> = r.get(7)?;
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?,
                "description": r.get::<_, String>(2)?, "genre": r.get::<_, String>(3)?,
                "source": r.get::<_, String>(4)?, "visibility": r.get::<_, String>(5)?,
                "owner": r.get::<_, Option<String>>(6)?,
                "count": r.get::<_, i64>(8)?, "size": r.get::<_, i64>(9)?,
                "created_at": r.get::<_, i64>(10)?,
                "cover": r.get::<_, bool>(11)?, "samples": r.get::<_, i64>(12)?, "presets": r.get::<_, i64>(13)?,
                "editable": user.is_admin || owner == Some(user.id),
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(rows))
}

struct Upload {
    name: String,
    description: String,
    genre: String,
    visibility: String,
    /// Ajoute au pack du même nom s'il existe déjà (envois depuis FL).
    append: bool,
}

async fn receive(app: &Shared, multipart: &mut Multipart, staging: &FsPath) -> Res<Upload> {
    let mut up = Upload { name: String::new(), description: String::new(), genre: String::new(), visibility: "shared".into(), append: false };
    let limit = app.cfg.max_upload;
    let mut total = 0u64;
    let mut files = 0usize;
    let mut keep_zip = false;
    let broken = |_| bad("Envoi interrompu ou invalide");
    while let Some(mut field) = multipart.next_field().await.map_err(broken)? {
        match field.name().unwrap_or("") {
            "name" => up.name = field.text().await.map_err(broken)?.trim().chars().take(100).collect(),
            "description" => up.description = field.text().await.map_err(broken)?.trim().chars().take(2000).collect(),
            "genre" => up.genre = field.text().await.map_err(broken)?.trim().chars().take(60).collect(),
            "visibility" => {
                if field.text().await.map_err(broken)? == "private" {
                    up.visibility = "private".into();
                }
            }
            // Précède les fichiers dans le formulaire.
            "keep_zip" => keep_zip = field.text().await.map_err(broken)? == "1",
            "append" => up.append = field.text().await.map_err(broken)? == "1",
            "files" => {
                let Some(rel) = field.file_name().and_then(clean_path) else { continue };
                let is_zip = !keep_zip && rel.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
                if !scan::is_indexed(&rel) && !covers::is_image(&rel) {
                    continue;
                }
                files += 1;
                if files > MAX_ENTRIES {
                    return Err(bad("Trop de fichiers"));
                }
                let target = if is_zip {
                    staging.join(format!("{}.upload", random_token()))
                } else {
                    unique(staging.join("files").join(rel))
                };
                tokio::fs::create_dir_all(target.parent().unwrap()).await?;
                let mut out = tokio::fs::File::create(&target).await?;
                while let Some(chunk) = field.chunk().await.map_err(broken)? {
                    total += chunk.len() as u64;
                    if total > limit {
                        return Err(AppError(StatusCode::PAYLOAD_TOO_LARGE, "Envoi trop volumineux".into()));
                    }
                    out.write_all(&chunk).await?;
                }
                out.flush().await?;
                drop(out);
                if is_zip {
                    let (zip, dest) = (target.clone(), staging.join("files"));
                    tokio::task::spawn_blocking(move || extract(&zip, &dest, limit.saturating_mul(4)))
                        .await?
                        .map_err(|e| bad(format!("ZIP refusé : {e}")))?;
                    tokio::fs::remove_file(&target).await?;
                }
            }
            _ => {}
        }
    }
    if up.name.is_empty() {
        return Err(bad("Donne un nom au pack"));
    }
    Ok(up)
}

fn publish(app: &Shared, user: &User, up: Upload, staged: &FsPath) -> Res<(i64, usize)> {
    let mut c = app.db.lock().unwrap();
    let tx = c.transaction()?;
    let existing: Option<i64> = if up.append {
        tx.query_row(
            "SELECT id FROM packs WHERE source='up' AND owner_id=?1 AND name=?2 ORDER BY id DESC",
            params![user.id, up.name],
            |r| r.get(0),
        )
        .optional()?
    } else {
        None
    };
    if let Some(id) = existing {
        let dest = app.root_dir("up").join(id.to_string());
        let mut count = 0;
        // Les images suivent aussi : un pack peut recevoir sa couverture après coup.
        for entry in walkdir::WalkDir::new(staged).into_iter().filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let relative = entry.path().strip_prefix(staged).map_err(|_| bad("Chemin refusé"))?;
            let target = unique(dest.join(relative));
            std::fs::create_dir_all(target.parent().unwrap())?;
            std::fs::rename(entry.path(), &target)?;
            if !scan::is_indexed(&target) {
                continue;
            }
            let inside = target.strip_prefix(&dest).map_err(|_| bad("Chemin refusé"))?;
            let inside = inside.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            let meta = std::fs::metadata(&target)?;
            scan::upsert(&tx, id, "up", &Found { rel: format!("{id}/{inside}"), size: meta.len() as i64, mtime: now() })?;
            count += 1;
        }
        tx.execute("UPDATE packs SET cover=?1 WHERE id=?2", params![covers::find(&dest), id])?;
        tx.commit()?;
        return Ok((id, count));
    }
    if list_files(staged, "x").is_empty() {
        return Err(bad("Aucun fichier reconnu"));
    }
    tx.execute(
        "INSERT INTO packs(source,name,description,genre,owner_id,visibility,created_at) VALUES('up',?1,?2,?3,?4,?5,?6)",
        params![up.name, up.description, up.genre, user.id, up.visibility, now()],
    )?;
    let id = tx.last_insert_rowid();
    let dest = app.root_dir("up").join(id.to_string());
    if dest.exists() {
        std::fs::remove_dir_all(&dest)?;
    }
    std::fs::rename(staged, &dest)?;
    let files = list_files(&dest, &id.to_string());
    for f in &files {
        scan::upsert(&tx, id, "up", f)?;
    }
    tx.execute("UPDATE packs SET cover=?1 WHERE id=?2", params![covers::find(&dest), id])?;
    tx.commit()?;
    Ok((id, files.len()))
}

pub async fn upload(State(app): State<Shared>, user: User, mut multipart: Multipart) -> Res<Json<serde_json::Value>> {
    let staging = app.cfg.data_dir.join("tmp").join(random_token());
    tokio::fs::create_dir_all(staging.join("files")).await?;
    let result = match receive(&app, &mut multipart, &staging).await {
        Ok(up) => publish(&app, &user, up, &staging.join("files")),
        Err(e) => Err(e),
    };
    let _ = tokio::fs::remove_dir_all(&staging).await;
    let (id, count) = result?;
    scan::request(&app, false);
    Ok(Json(serde_json::json!({ "id": id, "count": count })))
}

fn editable(app: &Shared, user: &User, id: i64) -> Res<(String, String)> {
    let row: Option<(Option<i64>, String, String)> = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT owner_id,source,name FROM packs WHERE id=?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let (owner, source, name) = row.ok_or_else(not_found)?;
    if !user.is_admin && owner != Some(user.id) {
        return Err(forbidden());
    }
    Ok((source, name))
}

#[derive(Deserialize)]
pub struct Edit {
    name: Option<String>,
    description: Option<String>,
    genre: Option<String>,
    visibility: Option<String>,
}

pub async fn edit(State(app): State<Shared>, user: User, Path(id): Path<i64>, Json(e): Json<Edit>) -> Res<Json<()>> {
    let (source, _) = editable(&app, &user, id)?;
    let c = app.db.lock().unwrap();
    // Le nom d'un pack de bibliothèque est celui de son dossier.
    if let Some(v) = e.name.filter(|v| source == "up" && !v.trim().is_empty()) {
        c.execute("UPDATE packs SET name=?2 WHERE id=?1", params![id, v.trim()])?;
    }
    if let Some(v) = e.description {
        c.execute("UPDATE packs SET description=?2 WHERE id=?1", params![id, v])?;
    }
    if let Some(v) = e.genre {
        c.execute("UPDATE packs SET genre=?2 WHERE id=?1", params![id, v])?;
    }
    if let Some(v) = e.visibility.filter(|v| v == "shared" || v == "private") {
        c.execute("UPDATE packs SET visibility=?2 WHERE id=?1", params![id, v])?;
    }
    Ok(Json(()))
}

pub async fn delete(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<()>> {
    let (source, _) = editable(&app, &user, id)?;
    if source != "up" {
        return Err(bad("Un pack du dossier principal se supprime depuis le dossier"));
    }
    app.db.lock().unwrap().execute("DELETE FROM packs WHERE id=?1", [id])?;
    let dir = app.root_dir("up").join(id.to_string());
    if dir.is_dir() {
        tokio::fs::remove_dir_all(dir).await?;
    }
    Ok(Json(()))
}

fn cleanup(tmp: &FsPath) {
    let Ok(entries) = std::fs::read_dir(tmp) else { return };
    for e in entries.filter_map(Result::ok) {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() > 6 * 3600));
        if old && e.path().extension().is_some_and(|x| x == "zip") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Construit et envoie le ZIP des samples visibles répondant au filtre.
pub async fn send_zip(app: &Shared, name: &str, mut sql: Sql, clause: &str, value: i64, req: Request) -> Res<Response> {
    sql.clauses.push(clause.to_string());
    sql.params.push(Value::from(value));
    let rows: Vec<(String, String, String)> = {
        let c = app.db.lock().unwrap();
        let mut st = c.prepare(&format!(
            "SELECT s.root,s.rel_path,p.name FROM samples s JOIN packs p ON p.id=s.pack_id WHERE {}",
            sql.where_sql()
        ))?;
        let rows = st.query_map(params_from_iter(sql.params), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    // root_dir() verrouille la base : à appeler après avoir relâché la connexion.
    let files: Vec<(PathBuf, String)> = rows
        .into_iter()
        .map(|(root, rel, pack)| {
            let inner = rel.split_once('/').map(|x| x.1).unwrap_or(&rel);
            let pack = clean_component(&pack).unwrap_or_else(|| "pack".into());
            (app.root_dir(&root).join(&rel), format!("{pack}/{inner}"))
        })
        .collect();
    if files.is_empty() {
        return Err(not_found());
    }
    let tmp = app.cfg.data_dir.join("tmp");
    cleanup(&tmp);
    let out = tmp.join(format!("{}.zip", random_token()));
    let target = out.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let mut zip = zip::ZipWriter::new(File::create(&target)?);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(true);
        let mut seen = HashSet::new();
        for (path, name) in files {
            let Ok(mut f) = File::open(&path) else { continue };
            let mut unique = name.clone();
            let mut i = 2;
            while !seen.insert(unique.to_lowercase()) {
                unique = match name.rsplit_once('.') {
                    Some((a, b)) => format!("{a} ({i}).{b}"),
                    None => format!("{name} ({i})"),
                };
                i += 1;
            }
            zip.start_file(unique, options)?;
            std::io::copy(&mut f, &mut zip)?;
        }
        zip.finish()?.flush()?;
        Ok(())
    })
    .await??;
    let file_name = format!("{}.zip", clean_component(name).unwrap_or_else(|| "pack".into()));
    let mut r = serve(out, req).await?;
    r.headers_mut().insert(header::CONTENT_DISPOSITION, attachment(&file_name));
    Ok(r)
}

pub async fn cover(State(app): State<Shared>, user: User, Path(id): Path<i64>, req: Request) -> Res<Response> {
    let mut sql = Sql::visible(&user);
    sql.clauses.push("p.id=?".into());
    sql.params.push(Value::from(id));
    let (source, name, cover): (String, String, String) = app
        .db
        .lock()
        .unwrap()
        .query_row(
            &format!("SELECT p.source,p.name,p.cover FROM packs p WHERE {}", sql.where_sql()),
            params_from_iter(sql.params.iter()),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(not_found)?;
    if cover.is_empty() {
        return Err(not_found());
    }
    let folder = if source == "lib" { name } else { id.to_string() };
    let mut r = serve(app.root_dir(&source).join(folder).join(cover), req).await?;
    r.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=600"));
    Ok(r)
}

pub async fn zip_pack(State(app): State<Shared>, user: User, Path(id): Path<i64>, req: Request) -> Res<Response> {
    let name: String = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT name FROM packs WHERE id=?1", [id], |r| r.get(0))
        .optional()?
        .ok_or_else(not_found)?;
    send_zip(&app, &name, Sql::visible(&user), "p.id=?", id, req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traversal_is_neutralised() {
        assert_eq!(clean_path("../../etc/passwd"), None);
        assert_eq!(clean_path("/abs/kick.wav"), Some(PathBuf::from("abs").join("kick.wav")));
        assert_eq!(clean_path("C:\\x\\CON.wav"), Some(PathBuf::from("C_").join("x").join("_CON.wav")));
    }
}
