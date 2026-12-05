//! Compilations rangées dans le dossier principal : chaque pack qu'elles contiennent remonte à sa
//! racine, avec le genre que citait leur nom. Seul un fichier identique à l'octet près est effacé.

use crate::admin::Admin;
use crate::dedup::same_content;
use crate::error::Res;
use crate::packs::unique;
use crate::policy::{audit, Origin};
use crate::scan::{self, Found};
use crate::unpack::{is_part, PARTS};
use crate::{covers, meta, storage, Shared};
use axum::extract::State;
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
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
    subs: BTreeSet<String>,
    /// Le nom ne désigne qu'un genre ou une compilation : à cocher d'office.
    sure: bool,
}

/// Les mots d'un nom qui lui sont propres, rubriques ôtées.
fn own_words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty() && !PARTS.split(' ').any(|p| p == *w))
        .map(str::to_string)
        .collect()
}

/// Dossier dont rien n'est posé à la racine et dont la plupart des sous-dossiers ne sont ni des
/// rubriques ni à son nom. Rend aussi si le nom suffit à en être sûr.
fn holds_packs<'a>(name: &str, inners: impl Iterator<Item = &'a str>) -> Option<(BTreeSet<String>, bool)> {
    let mut subs = BTreeSet::new();
    for inner in inners {
        subs.insert(inner.split_once('/')?.0.to_string());
    }
    let sure = meta::is_group_name(name);
    let own = if sure { Vec::new() } else { own_words(name) };
    let parts = subs.iter().filter(|s| is_part(s) || own_words(s).iter().any(|w| own.contains(w))).count();
    (!subs.is_empty() && (sure || subs.len() > 1) && parts * 2 < subs.len()).then_some((subs, sure))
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
        let Some((subs, sure)) = holds_packs(&name, inners) else { continue };
        let genre = if typed.is_empty() { meta::named_genre(&name).unwrap_or_default().to_string() } else { typed };
        out.push(Compilation { id, name, folder, uploaded, owner, visibility, vendor, genre, subs, sure });
    }
    Ok(out)
}

pub async fn preview(State(app): State<Shared>, _: Admin) -> Res<Json<Value>> {
    let library = app.library_dir();
    let found = tokio::task::spawn_blocking(move || compilations(&app)).await??;
    let rows: Vec<Value> = found
        .iter()
        .map(|p| {
            let subs: Vec<Value> = p.subs.iter().map(|s| json!({ "name": s, "taken": !storage::is_free(&library.join(s)) })).collect();
            json!({ "id": p.id, "name": p.name, "genre": p.genre, "sure": p.sure, "subs": subs })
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
        for pack in compilations(&work)?.into_iter().filter(|p| chosen.ids.contains(&p.id)) {
            for sub in &pack.subs {
                raise(&work, &pack, sub)?;
                moved += 1;
            }
            let c = work.db.lock().unwrap();
            c.execute("DELETE FROM packs WHERE id=?1 AND id NOT IN (SELECT pack_id FROM samples)", [pack.id])?;
            // Ne part que s'il ne reste rien dedans.
            let _ = std::fs::remove_dir(&pack.folder);
            names.push(pack.name);
        }
        Ok((moved, names))
    })
    .await??;
    audit(&app, Some((me.id, &me.username)), "tidy", &names.join(", "), &origin.address());
    scan::request(&app, false);
    Ok(Json(json!({ "moved": moved })))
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

/// Remonte un sous-dossier de la compilation à la racine du dossier principal.
fn raise(app: &Shared, pack: &Compilation, sub: &str) -> Res<()> {
    let library = app.library_dir();
    let source = pack.folder.join(sub);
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
                params![name, pack.genre, pack.vendor, pack.owner, pack.visibility, crate::db::now(), dest.to_string_lossy()],
            )?;
            tx.last_insert_rowid()
        }
        None => scan::lib_pack(&tx, &name)?,
    };
    tx.execute("UPDATE packs SET genre=?2 WHERE id=?1 AND genre=''", params![id, pack.genre])?;
    let (old, new) = if pack.uploaded { (pack.id.to_string(), id.to_string()) } else { (pack.name.clone(), name.clone()) };
    let slashed = |p: &Path| p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
    for rel in files {
        let (from, mut to) = (source.join(&rel), dest.join(&rel));
        let was = format!("{old}/{sub}/{}", slashed(&rel));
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
    // Les dossiers vidés, du plus profond au plus haut.
    for entry in walkdir::WalkDir::new(&source).contents_first(true).into_iter().filter_map(Result::ok) {
        if entry.file_type().is_dir() {
            let _ = std::fs::remove_dir(entry.path());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::holds_packs;

    fn found(name: &str, files: &[&str]) -> Option<bool> {
        holds_packs(name, files.iter().copied()).map(|f| f.1)
    }

    #[test]
    fn compilations_are_told_from_packs() {
        assert_eq!(found("Trap", &["Neon/a.wav", "Dusk/b.wav"]), Some(true));
        assert_eq!(found("Trap", &["Neon/a.wav"]), Some(true));
        assert_eq!(found("Downloads", &["Neon/a.wav", "Dusk/b.wav"]), Some(false));
        assert_eq!(found("Neon Drums", &["Kicks/a.wav", "Snares/b.wav"]), None);
        assert_eq!(found("Trap", &["a.wav", "Neon/b.wav"]), None);
    }
}
