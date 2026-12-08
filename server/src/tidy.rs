//! Compilations rangées dans le dossier principal : chaque pack qu'elles contiennent, aussi profond
//! soit-il, remonte à sa racine avec le genre que citaient les dossiers traversés. Seul un fichier identique à l'octet près est effacé.

use crate::admin::Admin;
use crate::dedup::{self, same_content};
use crate::error::Res;
use crate::packs::unique;
use crate::policy::{audit, Origin};
use crate::scan::{self, Found};
use crate::layout::{self, Root};
use crate::{covers, formats, meta, storage, unpack, App, Shared};
use axum::extract::{Query, State};
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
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

/// Un dossier temporaire ne peut remplacer la compilation que si aucun fichier ne restera
/// à côté des sous-packs remontés. Sinon le dossier d'origine doit rester à sa place.
fn can_set_aside(app: &App, pack: &Compilation) -> Res<bool> {
    if !pack.uploaded {
        return Ok(false);
    }
    let covered = |inside: &str| pack.subs.iter().any(|sub| {
        inside.strip_prefix(&sub.path).is_some_and(|tail| tail.starts_with('/'))
    });
    let indexed: Vec<String> = app.db.lock().unwrap()
        .prepare("SELECT rel_path FROM samples WHERE pack_id=?1")?
        .query_map([pack.id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if indexed.iter().any(|rel| !covered(rel.split_once('/').map_or(rel.as_str(), |p| p.1))) {
        return Ok(false);
    }
    for entry in walkdir::WalkDir::new(&pack.folder) {
        let Ok(entry) = entry else { return Ok(false) };
        if entry.file_type().is_file() {
            let Ok(rel) = entry.path().strip_prefix(&pack.folder) else { return Ok(false) };
            if !covered(&rel.to_string_lossy().replace('\\', "/")) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn set_aside(app: &App, pack: &mut Compilation) -> Res<()> {
    let aside = pack.folder.with_file_name(format!(".tri-{}", pack.id));
    std::fs::rename(&pack.folder, &aside)?;
    // Le dossier peut encore contenir des samples si l'opération est interrompue : le chemin
    // enregistré doit suivre le renommage avant tout déplacement de fichier.
    if let Err(e) = app.db.lock().unwrap().execute(
        "UPDATE packs SET dir=?2 WHERE id=?1",
        params![pack.id, aside.to_string_lossy()],
    ) {
        let _ = std::fs::rename(&aside, &pack.folder);
        return Err(e.into());
    }
    pack.folder = aside;
    Ok(())
}

pub async fn apply(State(app): State<Shared>, Admin(me): Admin, origin: Origin, Json(chosen): Json<Chosen>) -> Res<Json<Value>> {
    let work = app.clone();
    let (moved, names) = tokio::task::spawn_blocking(move || -> Res<(usize, Vec<String>)> {
        let _library = work.scan.library.lock().unwrap();
        let (mut moved, mut names) = (0, Vec::new());
        for mut pack in compilations(&work)?.into_iter().filter(|p| chosen.ids.contains(&p.id)) {
            // Un pack du même nom que le dossier qui l'enveloppe doit pouvoir prendre sa place.
            let own = pack.folder.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if pack.subs.iter().any(|s| s.name().to_lowercase() == own) && can_set_aside(&work, &pack)? {
                set_aside(&work, &mut pack)?;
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

/* ---------- dossiers en double à la racine ---------- */

/// Un dossier de la racine dont un autre dossier du même nom reprend le contenu.
struct Double {
    name: String,
    folder: PathBuf,
    into: PathBuf,
    /// Compte du pack importé qu'est le dossier.
    owner: String,
    same: usize,
    extra: usize,
    size: u64,
}

/// Restes que le système sème dans les dossiers : seuls fichiers effacés sans exemplaire ailleurs.
fn clutter(rel: &Path) -> bool {
    let name = rel.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    name.starts_with("._")
        || [".ds_store", "thumbs.db", "ehthumbs.db", "desktop.ini"].contains(&name.as_str())
        || rel.iter().any(|part| part == "__MACOSX")
}

/// Fichiers d'un dossier : chemin à l'intérieur et taille.
fn files_in(folder: &Path) -> Vec<(PathBuf, u64)> {
    walkdir::WalkDir::new(folder)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| !e.file_type().is_dir())
        .filter_map(|e| Some((e.path().strip_prefix(folder).ok()?.to_path_buf(), e.metadata().ok()?.len())))
        .collect()
}

fn file_key(rel: &Path, size: u64) -> (String, u64) {
    (rel.file_name().unwrap_or_default().to_string_lossy().to_lowercase(), size)
}

/// Le nom sans le « (2) » ajouté à une copie.
fn unnumbered(name: &str) -> &str {
    name.strip_suffix(')')
        .and_then(|n| n.rsplit_once(" ("))
        .filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |x| x.0)
}

/// Le pack importé rangé dans ce dossier de la racine ; sinon c'est un dossier du dossier principal.
fn imported(c: &Connection, folder: &Path) -> rusqlite::Result<Option<(i64, Option<i64>, String, String)>> {
    c.query_row(
        "SELECT p.id,p.owner_id,p.visibility,IFNULL(u.username,'') FROM packs p LEFT JOIN users u ON u.id=p.owner_id
         WHERE p.source='up' AND p.dir=?1",
        [folder.to_string_lossy()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .optional()
}

fn doubles(app: &App) -> Res<Vec<Double>> {
    let library = app.library_dir();
    let folders: Vec<(usize, PathBuf)> = walkdir::WalkDir::new(&library)
        .min_depth(1)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            e.file_type().is_dir() && !name.starts_with('.') && name != "__MACOSX"
        })
        .filter_map(Result::ok)
        .map(|e| (e.depth(), e.into_path()))
        .collect();
    let name_of = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut named: HashMap<String, Vec<(&Path, usize)>> = HashMap::new();
    for (depth, path) in &folders {
        named.entry(unpack::bare(&name_of(path))).or_default().push((path, *depth));
    }
    let mut out = Vec::new();
    for (_, folder) in folders.iter().filter(|f| f.0 == 1) {
        let name = name_of(folder);
        let wanted = unnumbered(&name);
        // « Kicks » ou « Drums » se retrouvent dans tous les packs : ce nom ne prouve rien.
        if dedup::vague(wanted) {
            continue;
        }
        let Some(others) = named.get(&unpack::bare(wanted)) else { continue };
        let mine = files_in(folder);
        // Entre deux dossiers de la racine, la copie numérotée ou la moins fournie s'efface.
        let rank = |n: &str, count: usize| (unnumbered(n) == n, count, std::cmp::Reverse(n.to_lowercase()));
        let mut best: Option<(usize, usize, u64, &Path)> = None;
        for &(other, depth) in others {
            if other.starts_with(folder) {
                continue;
            }
            let theirs = files_in(other);
            if depth == 1 && rank(&name_of(other), theirs.len()) < rank(&name, mine.len()) {
                continue;
            }
            let known: HashSet<(String, u64)> = theirs.iter().map(|(rel, size)| file_key(rel, *size)).collect();
            let (mut same, mut extra, mut size) = (0, 0, 0);
            for (rel, bytes) in mine.iter().filter(|f| !clutter(&f.0)) {
                if known.contains(&file_key(rel, *bytes)) {
                    same += 1;
                    size += bytes;
                } else {
                    extra += 1;
                }
            }
            if same > 0 && best.is_none_or(|b| same > b.0) {
                best = Some((same, extra, size, other));
            }
        }
        let Some((same, extra, size, into)) = best else { continue };
        let c = app.db.lock().unwrap();
        let from = imported(&c, folder)?;
        let top = into.strip_prefix(&library).ok().and_then(|r| r.iter().next()).map(|n| library.join(n));
        let to = match &top {
            Some(top) => imported(&c, top)?,
            None => continue,
        };
        // Réunir deux dossiers ne doit ni montrer un pack privé, ni en retirer un partagé aux autres.
        let audience = |p: &Option<(i64, Option<i64>, String, String)>| match p {
            Some((_, owner, visibility, _)) if visibility != "shared" => Some(*owner),
            _ => None,
        };
        if audience(&from) != audience(&to) {
            continue;
        }
        let owner = from.map_or_else(String::new, |p| p.3);
        out.push(Double { name, folder: folder.clone(), into: into.to_path_buf(), owner, same, extra, size });
    }
    Ok(out)
}

pub async fn doubles_preview(State(app): State<Shared>, _: Admin) -> Res<Json<Value>> {
    let rows = tokio::task::spawn_blocking(move || -> Res<Vec<Value>> {
        let library = app.library_dir();
        Ok(doubles(&app)?
            .into_iter()
            .map(|d| {
                let into = d.into.strip_prefix(&library).unwrap_or(&d.into).iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("/");
                json!({ "name": d.name, "into": into, "owner": d.owner, "same": d.same, "extra": d.extra, "size": d.size })
            })
            .collect())
    })
    .await??;
    Ok(Json(json!(rows)))
}

#[derive(Deserialize)]
pub struct Folders {
    names: Vec<String>,
}

/// Vide dans l'autre dossier, puis efface, les dossiers cochés que la recherche désigne encore.
pub async fn doubles_apply(State(app): State<Shared>, Admin(me): Admin, origin: Origin, Json(chosen): Json<Folders>) -> Res<Json<Value>> {
    let work = app.clone();
    let (done, erased, moved, failed) = tokio::task::spawn_blocking(move || -> Res<(Vec<String>, usize, usize, Vec<String>)> {
        let _library = work.scan.library.lock().unwrap();
        let wanted: HashSet<String> = chosen.names.into_iter().collect();
        let (mut done, mut erased, mut moved, mut failed) = (Vec::new(), 0, 0, Vec::new());
        for double in doubles(&work)?.into_iter().filter(|d| wanted.contains(&d.name)) {
            // Un nettoyage précédent peut avoir emporté l'un des deux.
            if !double.folder.is_dir() || !double.into.is_dir() {
                continue;
            }
            match absorb(&work, &double) {
                Ok((gone, kept)) => {
                    erased += gone;
                    moved += kept;
                    done.push(double.name);
                }
                Err(e) => failed.push(format!("{} ({})", double.name, e.1)),
            }
        }
        Ok((done, erased, moved, failed))
    })
    .await??;
    audit(&app, Some((me.id, &me.username)), "doubles", &done.join(", "), &origin.address());
    scan::request(&app, false);
    Ok(Json(json!({ "removed": done.len(), "erased": erased, "moved": moved, "failed": failed })))
}

/// Efface du dossier tout ce que l'autre possède à l'octet près, y déplace le reste, et retire le
/// dossier vidé. Favoris, collections et projets suivent l'exemplaire gardé.
fn absorb(app: &Shared, double: &Double) -> Res<(usize, usize)> {
    let library = app.library_dir();
    let slashed = |p: &Path| p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
    let inside = double.into.strip_prefix(&library).unwrap_or(&double.into);
    let top = inside.iter().next().unwrap_or_default().to_string_lossy().into_owned();
    let mut theirs: HashMap<(String, u64), Vec<PathBuf>> = HashMap::new();
    for (rel, size) in files_in(&double.into) {
        theirs.entry(file_key(&rel, size)).or_default().push(rel);
    }
    let mine = files_in(&double.folder);
    let (from, to) = {
        let c = app.db.lock().unwrap();
        (imported(&c, &double.folder)?.map(|p| p.0), imported(&c, &library.join(&top))?.map(|p| p.0))
    };
    // Début des chemins indexés de chaque côté : un pack importé y porte son identifiant.
    let (from_root, from_base) = match from {
        Some(id) => ("up", id.to_string()),
        None => ("lib", double.name.clone()),
    };
    let (to_root, to_base) = match to {
        Some(id) => {
            let rest = slashed(&inside.iter().skip(1).collect::<PathBuf>());
            ("up", if rest.is_empty() { id.to_string() } else { format!("{id}/{rest}") })
        }
        None => ("lib", slashed(inside)),
    };
    let (mut erased, mut moved) = (0, 0);
    for (rel, size) in mine {
        let source = double.folder.join(&rel);
        if clutter(&rel) {
            std::fs::remove_file(&source)?;
            continue;
        }
        let twin = theirs
            .get(&file_key(&rel, size))
            .and_then(|found| found.iter().find(|other| same_content(&source, &double.into.join(other))));
        let kept = match twin {
            Some(other) => {
                std::fs::remove_file(&source)?;
                erased += 1;
                other.clone()
            }
            None => {
                let dest = unique(double.into.join(&rel));
                std::fs::create_dir_all(dest.parent().unwrap())?;
                storage::move_path(&source, &dest)?;
                moved += 1;
                dest.strip_prefix(&double.into).unwrap_or(&rel).to_path_buf()
            }
        };
        // La base suit fichier par fichier : une interruption ne laisse rien de décalé.
        let mut c = app.db.lock().unwrap();
        let tx = c.transaction()?;
        let found = |root: &str, path: &str| -> rusqlite::Result<Option<(i64, i64, i64)>> {
            tx.query_row("SELECT id,size,mtime FROM samples WHERE root=?1 AND rel_path=?2", params![root, path], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()
        };
        let old = found(from_root, &format!("{from_base}/{}", slashed(&rel)))?;
        let now = format!("{to_base}/{}", slashed(&kept));
        let there = found(to_root, &now)?;
        match (old, there) {
            (Some((gone, ..)), Some((stays, ..))) => {
                hand_over(&tx, gone, stays)?;
                tx.execute("DELETE FROM samples WHERE id=?1", [gone])?;
            }
            (Some((sample, size, mtime)), None) => {
                let pack = match to {
                    Some(id) => id,
                    None => scan::lib_pack(&tx, &top)?,
                };
                let (folder, filename) = now.rsplit_once('/').unwrap_or(("", &now));
                tx.execute(
                    "UPDATE samples SET pack_id=?2, root=?3, rel_path=?4, folder=?5, filename=?6 WHERE id=?1",
                    params![sample, pack, to_root, now, folder, filename],
                )?;
                // Relit le classement tiré des noms, sans toucher à ce qui a été corrigé à la main.
                scan::upsert(&tx, pack, to_root, &Found { rel: now.clone(), size, mtime })?;
            }
            _ => {}
        }
        tx.commit()?;
    }
    prune(&double.folder);
    let c = app.db.lock().unwrap();
    match from {
        Some(id) => c.execute("DELETE FROM packs WHERE id=?1 AND id NOT IN (SELECT pack_id FROM samples)", [id])?,
        None => c.execute(
            "DELETE FROM packs WHERE source='lib' AND name=?1 AND id NOT IN (SELECT pack_id FROM samples)",
            [&double.name],
        )?,
    };
    if let Some(id) = to {
        c.execute("UPDATE packs SET cover=?2 WHERE id=?1", params![id, covers::find(&library.join(&top))])?;
    }
    Ok((erased, moved))
}

/// Ce qui visait un fichier effacé vise désormais l'exemplaire gardé.
fn hand_over(c: &Connection, gone: i64, stays: i64) -> rusqlite::Result<()> {
    for table in ["favorites", "collection_items", "project_meta"] {
        c.execute(&format!("UPDATE OR IGNORE {table} SET sample_id=?2 WHERE sample_id=?1"), params![gone, stays])?;
    }
    Ok(())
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

#[derive(Default, Deserialize)]
pub struct ForeignFilter {
    #[serde(default)]
    software: String,
}

fn ableton_project(file: &Foreign) -> bool {
    let path = if file.inside.is_empty() { &file.rel } else { &file.inside };
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("als"))
}

pub async fn foreign_preview(State(app): State<Shared>, _: Admin, Query(filter): Query<ForeignFilter>) -> Res<Json<Value>> {
    let found = tokio::task::spawn_blocking(move || foreign(&app)).await??;
    let rows: Vec<Value> = found
        .iter()
        .filter(|f| filter.software != "ableton" || ableton_project(f))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ableton_cleanup_only_selects_sets_and_archives_of_sets() {
        let file = |rel: &str, inside: &str| Foreign {
            id: 1, pack_id: 1, pack: String::new(), owner: String::new(), root: "lib".into(),
            rel: rel.into(), size: 0, inside: inside.into(),
        };
        assert!(ableton_project(&file("Set.als", "")));
        assert!(ableton_project(&file("Set.zip", "Set/Set.als")));
        assert!(!ableton_project(&file("Pack.alp", "")));
        assert!(!ableton_project(&file("Clips.alc", "")));
        assert!(!ableton_project(&file("Song.flp", "")));
        assert!(!ableton_project(&file("Other.zip", "Song.rpp")));
    }

    #[test]
    fn an_import_with_remaining_files_keeps_its_directory() {
        let base = std::env::temp_dir().join(format!("legabrowser-tidy-{}", crate::auth::random_token()));
        let library = base.join("library");
        let data = base.join("data");
        let folder = library.join("Kit");
        std::fs::create_dir_all(folder.join("Kit/Drums")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(folder.join("Kit/Drums/kick.wav"), b"audio").unwrap();
        std::fs::write(folder.join("left.wav"), b"other").unwrap();
        let cfg = crate::Config {
            library_dir: library, data_dir: data.clone(), allow_registration: true,
            secure_cookie: false, max_upload: 1 << 20, ignore_ip_rules: false,
        };
        let app = App::new(cfg, crate::db::open(&data.join("legasplice.db")).unwrap());
        let id = {
            let c = app.db.lock().unwrap();
            c.execute(
                "INSERT INTO packs(source,name,created_at,dir) VALUES('up','Kit',0,?1)",
                [folder.to_string_lossy().as_ref()],
            ).unwrap();
            let id = c.last_insert_rowid();
            for rel in [format!("{id}/Kit/Drums/kick.wav"), format!("{id}/left.wav")] {
                scan::upsert(&c, id, "up", &Found { rel, size: 5, mtime: 0 }).unwrap();
            }
            id
        };
        let mut pack = Compilation {
            id, name: "Kit".into(), folder: folder.clone(), uploaded: true,
            owner: None, visibility: "shared".into(), vendor: String::new(),
            genre: String::new(),
            subs: vec![Root { path: "Kit".into(), sure: true, genre: None }],
        };
        assert!(!can_set_aside(&app, &pack).unwrap_or_else(|e| panic!("{}", e.1)));
        std::fs::remove_file(folder.join("left.wav")).unwrap();
        app.db.lock().unwrap().execute("DELETE FROM samples WHERE rel_path=?1", [format!("{id}/left.wav")]).unwrap();
        assert!(can_set_aside(&app, &pack).unwrap_or_else(|e| panic!("{}", e.1)));
        set_aside(&app, &mut pack).unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!(storage::pack_dir(&app, id), pack.folder);
        assert!(storage::file_path(&app, "up", &format!("{id}/Kit/Drums/kick.wav")).is_file());

        drop(app);
        std::fs::remove_dir_all(base).unwrap();
    }
}
