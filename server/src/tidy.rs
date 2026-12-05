//! Compilations rangées dans le dossier principal : chaque pack qu'elles contiennent, aussi profond
//! soit-il, remonte à sa racine avec le genre que citaient les dossiers traversés. Seul un fichier identique à l'octet près est effacé.

use crate::admin::Admin;
use crate::dedup::same_content;
use crate::error::Res;
use crate::packs::unique;
use crate::policy::{audit, Origin};
use crate::scan::{self, Found};
use crate::layout::{self, Root};
use crate::{covers, formats, meta, storage, unpack, Shared};
use axum::extract::State;
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

struct Compilation {
    id: i64,
    name: String,
    folder: PathBuf,
    uploaded: bool,
    owner: Option<i64>,
    visibility: String,
    vendor: String,
    genre: String,
    subs: Vec<Root>,
}

fn compilations(app: &Shared) -> Res<Vec<Compilation>> {
    let library = app.library_dir();
    let c = app.db.lock().unwrap();
    let packs: Vec<(i64, String, String, String, Option<i64>, String, String, String)> = c
        .prepare("SELECT id,name,source,dir,owner_id,visibility,vendor,genre FROM packs ORDER BY name COLLATE NOCASE")?
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut files = c.prepare("SELECT rel_path FROM samples WHERE pack_id=?1")?;
    let mut out = Vec::new();
    for (id, name, source, dir, owner, visibility, vendor, typed) in packs {
        let uploaded = source == "up";
        let folder = if uploaded { PathBuf::from(dir) } else { library.join(&name) };
        if folder.parent() != Some(library.as_path()) || !folder.is_dir() || (!uploaded && name == "Divers") {
            continue;
        }
        let rels: Vec<String> = files.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        let inners = rels.iter().map(|r| r.split_once('/').map_or(r.as_str(), |x| x.1));
        let subs = layout::roots(&name, inners, false);
        if subs.is_empty() {
            continue;
        }
        let genre = if typed.is_empty() { meta::named_genre(&name).unwrap_or_default().to_string() } else { typed };
        out.push(Compilation { id, name, folder, uploaded, owner, visibility, vendor, genre, subs });
    }
    Ok(out)
}

pub async fn preview(State(app): State<Shared>, _: Admin) -> Res<Json<Value>> {
    let library = app.library_dir();
    let found = tokio::task::spawn_blocking(move || compilations(&app)).await??;
    let rows: Vec<Value> = found
        .iter()
        .map(|p| {
            let taken = |s: &Root| library.join(s.name()) != p.folder && !storage::is_free(&library.join(s.name()));
            let subs: Vec<Value> = p.subs.iter().map(|s| json!({ "name": s.path, "taken": taken(s) })).collect();
            let genre = p.subs.iter().find_map(|s| s.genre).unwrap_or(&p.genre);
            // À cocher d'office quand aucun dossier ne prête au doute.
            json!({ "id": p.id, "name": p.name, "genre": genre, "sure": p.subs.iter().all(|s| s.sure), "subs": subs })
        })
        .collect();
    Ok(Json(json!(rows)))
}

#[derive(Deserialize)]
pub struct Chosen {
    ids: Vec<i64>,
}

pub async fn apply(State(app): State<Shared>, Admin(me): Admin, origin: Origin, Json(chosen): Json<Chosen>) -> Res<Json<Value>> {
    let work = app.clone();
    let (moved, names) = tokio::task::spawn_blocking(move || -> Res<(usize, Vec<String>)> {
        let _library = work.scan.library.lock().unwrap();
        let (mut moved, mut names) = (0, Vec::new());
        for mut pack in compilations(&work)?.into_iter().filter(|p| chosen.ids.contains(&p.id)) {
            // Un pack du même nom que le dossier qui l'enveloppe doit pouvoir prendre sa place.
            let own = pack.folder.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if pack.subs.iter().any(|s| s.name().to_lowercase() == own) {
                let aside = pack.folder.with_file_name(format!(".tri-{}", pack.id));
                std::fs::rename(&pack.folder, &aside)?;
                pack.folder = aside;
            }
            for sub in &pack.subs {
                raise(&work, &pack, sub)?;
                moved += 1;
            }
            let c = work.db.lock().unwrap();
            c.execute("DELETE FROM packs WHERE id=?1 AND id NOT IN (SELECT pack_id FROM samples)", [pack.id])?;
            drop(c);
            prune(&pack.folder);
            names.push(pack.name);
        }
        Ok((moved, names))
    })
    .await??;
    audit(&app, Some((me.id, &me.username)), "tidy", &names.join(", "), &origin.address());
    scan::request(&app, false);
    Ok(Json(json!({ "moved": moved })))
}

/* ---------- projets d'autres logiciels ---------- */

struct Foreign {
    id: i64,
    pack_id: i64,
    pack: String,
    owner: String,
    root: String,
    rel: String,
    size: u64,
    /// Projet trouvé dans l'archive ; vide pour un fichier de projet.
    inside: String,
}

/// Projets qui ne sont pas des projets FL, et archives qui n'en emballent qu'un.
fn foreign(app: &Shared) -> Res<Vec<Foreign>> {
    let found: Vec<(Foreign, String)> = app
        .db
        .lock()
        .unwrap()
        .prepare(
            "SELECT s.id,p.id,p.name,IFNULL(u.username,''),s.root,s.rel_path,s.size,lower(s.ext)
             FROM samples s JOIN packs p ON p.id=s.pack_id LEFT JOIN users u ON u.id=p.owner_id
             WHERE s.family IN ('project','archive') ORDER BY p.name COLLATE NOCASE, s.rel_path",
        )?
        .query_map([], |r| {
            let file = Foreign {
                id: r.get(0)?,
                pack_id: r.get(1)?,
                pack: r.get(2)?,
                owner: r.get(3)?,
                root: r.get(4)?,
                rel: r.get(5)?,
                size: r.get::<_, i64>(6)? as u64,
                inside: String::new(),
            };
            Ok((file, r.get(7)?))
        })?
        .collect::<Result<_, _>>()?;
    // Les archives sont ouvertes une fois la base rendue.
    Ok(found
        .into_iter()
        .filter_map(|(mut file, ext)| {
            if formats::is_foreign_project(&ext) {
                return Some(file);
            }
            file.inside = unpack::foreign_project(&storage::file_path(app, &file.root, &file.rel))?;
            Some(file)
        })
        .collect())
}

pub async fn foreign_preview(State(app): State<Shared>, _: Admin) -> Res<Json<Value>> {
    let found = tokio::task::spawn_blocking(move || foreign(&app)).await??;
    let rows: Vec<Value> = found
        .iter()
        .map(|f| {
            let path = f.rel.split_once('/').filter(|_| f.root == "up").map_or(f.rel.as_str(), |x| x.1);
            json!({ "id": f.id, "pack": f.pack, "owner": f.owner, "path": path, "size": f.size, "inside": f.inside })
        })
        .collect();
    Ok(Json(json!(rows)))
}

/// Efface du disque les projets cochés ; seuls ceux que la recherche désigne encore peuvent l'être.
pub async fn foreign_delete(State(app): State<Shared>, Admin(me): Admin, origin: Origin, Json(chosen): Json<Chosen>) -> Res<Json<Value>> {
    let work = app.clone();
    let (removed, failed) = tokio::task::spawn_blocking(move || -> Res<(Vec<String>, Vec<String>)> {
        let _library = work.scan.library.lock().unwrap();
        let library = work.library_dir();
        let wanted: HashSet<i64> = chosen.ids.into_iter().collect();
        let (mut removed, mut failed) = (Vec::new(), Vec::new());
        for file in foreign(&work)?.into_iter().filter(|f| wanted.contains(&f.id)) {
            let path = storage::file_path(&work, &file.root, &file.rel);
            let name = format!("{} : {}", file.pack, file.rel.rsplit('/').next().unwrap_or(&file.rel));
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    failed.push(format!("{name} ({e})"));
                    continue;
                }
                _ => {}
            }
            // Les dossiers que cet effacement vide disparaissent avec le fichier.
            let mut folder = path.parent();
            while let Some(dir) = folder.filter(|d| *d != library && d.starts_with(&library)) {
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
                folder = dir.parent();
            }
            let c = work.db.lock().unwrap();
            c.execute("DELETE FROM samples WHERE id=?1", [file.id])?;
            c.execute("DELETE FROM packs WHERE id=?1 AND id NOT IN (SELECT pack_id FROM samples)", [file.pack_id])?;
            removed.push(name);
        }
        Ok((removed, failed))
    })
    .await??;
    audit(&app, Some((me.id, &me.username)), "projects_delete", &removed.join(", "), &origin.address());
    Ok(Json(json!({ "removed": removed.len(), "failed": failed })))
}

/// Le pack déjà rangé sous ce nom à la racine, s'il est de même nature et partage un fichier avec
/// celui qu'on remonte : les deux sont alors le même.
fn twin(c: &Connection, pack: &Compilation, source: &Path, dest: &Path, name: &str) -> rusqlite::Result<Option<i64>> {
    let found: Option<i64> = c
        .query_row(
            "SELECT id FROM packs WHERE id<>?1 AND source=?2 AND visibility=?3 AND owner_id IS ?4
             AND CASE source WHEN 'up' THEN dir=?5 ELSE name=?6 END",
            params![pack.id, if pack.uploaded { "up" } else { "lib" }, pack.visibility, pack.owner, dest.to_string_lossy(), name],
            |r| r.get(0),
        )
        .optional()?;
    let shared = || {
        walkdir::WalkDir::new(source).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()).any(|e| {
            e.path().strip_prefix(source).is_ok_and(|rel| same_content(e.path(), &dest.join(rel)))
        })
    };
    Ok(found.filter(|_| shared()))
}

/// Efface les dossiers vidés, du plus profond au plus haut ; ceux qui gardent un fichier restent.
fn prune(folder: &Path) {
    for entry in walkdir::WalkDir::new(folder).contents_first(true).into_iter().filter_map(Result::ok) {
        if entry.file_type().is_dir() {
            let _ = std::fs::remove_dir(entry.path());
        }
    }
}

/// Remonte un pack de la compilation à la racine du dossier principal.
fn raise(app: &Shared, pack: &Compilation, root_of: &Root) -> Res<()> {
    let library = app.library_dir();
    let (path, sub) = (root_of.path.as_str(), root_of.name());
    let genre = root_of.genre.map_or_else(|| pack.genre.clone(), str::to_string);
    let source = pack.folder.join(path);
    let wanted = library.join(sub);
    let merged = twin(&app.db.lock().unwrap(), pack, &source, &wanted, sub)?;
    let dest = match merged {
        Some(_) => wanted,
        None if storage::is_free(&wanted) => wanted,
        // Un autre pack porte déjà ce nom : on précise d'où vient celui-ci.
        None => storage::new_dir(&library, &format!("{sub} ({})", pack.name), pack.id),
    };
    let name = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();

    let files: Vec<PathBuf> = walkdir::WalkDir::new(&source)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| !e.file_type().is_dir())
        .filter_map(|e| e.path().strip_prefix(&source).ok().map(Path::to_path_buf))
        .collect();

    let mut c = app.db.lock().unwrap();
    let tx = c.transaction()?;
    let root = if pack.uploaded { "up" } else { "lib" };
    let id = match merged {
        Some(id) => id,
        None if pack.uploaded => {
            tx.execute(
                "INSERT INTO packs(source,name,genre,vendor,owner_id,visibility,created_at,dir) VALUES('up',?1,?2,?3,?4,?5,?6,?7)",
                params![name, genre, pack.vendor, pack.owner, pack.visibility, crate::db::now(), dest.to_string_lossy()],
            )?;
            tx.last_insert_rowid()
        }
        None => scan::lib_pack(&tx, &name)?,
    };
    tx.execute("UPDATE packs SET genre=?2 WHERE id=?1 AND genre=''", params![id, genre])?;
    let (old, new) = if pack.uploaded { (pack.id.to_string(), id.to_string()) } else { (pack.name.clone(), name.clone()) };
    let slashed = |p: &Path| p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
    for rel in files {
        let (from, mut to) = (source.join(&rel), dest.join(&rel));
        let was = format!("{old}/{path}/{}", slashed(&rel));
        let row: Option<(i64, i64, i64)> = tx
            .query_row("SELECT id,size,mtime FROM samples WHERE root=?1 AND rel_path=?2", params![root, was], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        if merged.is_some() && same_content(&from, &to) {
            std::fs::remove_file(&from)?;
            if let Some((gone, ..)) = row {
                let kept = format!("{new}/{}", slashed(&rel));
                for table in ["favorites", "collection_items", "project_meta"] {
                    tx.execute(
                        &format!("UPDATE OR IGNORE {table} SET sample_id=(SELECT id FROM samples WHERE root=?2 AND rel_path=?3)
                                  WHERE sample_id=?1 AND EXISTS(SELECT 1 FROM samples WHERE root=?2 AND rel_path=?3)"),
                        params![gone, root, kept],
                    )?;
                }
                tx.execute("DELETE FROM samples WHERE id=?1", [gone])?;
            }
            continue;
        }
        to = unique(to);
        std::fs::create_dir_all(to.parent().unwrap())?;
        storage::move_path(&from, &to)?;
        let Some((sample, size, mtime)) = row else { continue };
        let inside = slashed(to.strip_prefix(&dest).unwrap_or(&rel));
        let now = format!("{new}/{inside}");
        let (folder, filename) = now.rsplit_once('/').unwrap_or(("", &now));
        tx.execute("DELETE FROM samples WHERE root=?1 AND rel_path=?2 AND id<>?3", params![root, now, sample])?;
        tx.execute(
            "UPDATE samples SET pack_id=?2, rel_path=?3, folder=?4, filename=?5 WHERE id=?1",
            params![sample, id, now, folder, filename],
        )?;
        // Relit le classement tiré des noms, sans toucher à ce qui a été corrigé à la main.
        scan::upsert(&tx, id, root, &Found { rel: now.clone(), size, mtime })?;
    }
    if pack.uploaded {
        tx.execute("UPDATE packs SET cover=?2 WHERE id=?1", params![id, covers::find(&dest)])?;
    }
    tx.commit()?;
    prune(&source);
    Ok(())
}
