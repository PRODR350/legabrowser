//! Indexation du dossier principal et analyse en arrière-plan.

use crate::storage;
use crate::covers;
use crate::{analyze, db::now, formats, meta, projects, App};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use crate::packs::{clean_component, is_mac_junk};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct ScanState {
    pub running: AtomicBool,
    rerun: AtomicBool,
    prune_all: AtomicBool,
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    gate: Mutex<()>,
    /// Tenu pendant un parcours ou un rangement du dossier principal. Se prend avant la base.
    pub library: Mutex<()>,
}

pub struct Found {
    pub rel: String,
    pub size: i64,
    pub mtime: i64,
}

/// `prune_all` : supprimer les entrées disparues même si le dossier est vide.
pub fn request(app: &Arc<App>, prune_all: bool) {
    let s = &app.scan;
    let _g = s.gate.lock().unwrap();
    if prune_all {
        s.prune_all.store(true, SeqCst);
    }
    s.rerun.store(true, SeqCst);
    if s.running.swap(true, SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || loop {
        {
            let _g = app.scan.gate.lock().unwrap();
            if !app.scan.rerun.swap(false, SeqCst) {
                app.scan.running.store(false, SeqCst);
                break;
            }
        }
        let prune = app.scan.prune_all.swap(false, SeqCst);
        if let Err(e) = index_library(&app, prune) {
            eprintln!("scan: {e:#}");
        }
        if let Err(e) = check_presence(&app) {
            eprintln!("présence: {e:#}");
        }
        analyze_pending(&app);
    });
}

/// Fichiers indexés, images candidates aux couvertures, et faux si un dossier n'a pas pu être lu.
/// Les restes `__MACOSX` rencontrés sont effacés du disque.
fn walk(dir: &Path) -> (Vec<Found>, Vec<(String, u64)>, bool) {
    let mut out = Vec::new();
    let mut images = Vec::new();
    let mut complete = true;
    let mut junk = Vec::new();
    let walker = walkdir::WalkDir::new(dir).into_iter().filter_entry(|e| {
        if e.depth() == 0 {
            return true;
        }
        let name = e.file_name().to_string_lossy();
        if is_mac_junk(&name) {
            junk.push(e.path().to_path_buf());
            return false;
        }
        !name.starts_with('.')
    });
    for entry in walker {
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let image = covers::is_image(entry.path());
        if !image && !is_indexed(entry.path()) {
            continue;
        }
        let Ok(md) = entry.metadata() else { continue };
        let Ok(rel) = entry.path().strip_prefix(dir) else { continue };
        if image {
            images.push((rel.to_string_lossy().replace('\\', "/"), md.len()));
            continue;
        }
        let mtime = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        out.push(Found {
            rel: rel.to_string_lossy().replace('\\', "/"),
            size: md.len() as i64,
            mtime,
        });
    }
    for path in junk {
        let removed = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        if let Err(e) = removed {
            eprintln!("scan: {} non effacé : {e}", path.display());
        }
    }
    (out, images, complete)
}

pub fn is_indexed(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| formats::family(e).is_some())
}

/// Liste de plugins au format des tags : ",a,b,".
pub fn plugin_list<S: AsRef<str>>(names: &[S]) -> String {
    let names: Vec<String> = names
        .iter()
        .map(|n| n.as_ref().trim().replace(',', " "))
        .filter(|n| !n.is_empty() && n.len() <= 80)
        .collect();
    if names.is_empty() { String::new() } else { format!(",{},", names.join(",")) }
}

pub fn lib_pack(c: &Connection, name: &str) -> rusqlite::Result<i64> {
    if let Some(id) = c
        .query_row("SELECT id FROM packs WHERE source='lib' AND name=?1", [name], |r| r.get(0))
        .optional()?
    {
        return Ok(id);
    }
    c.execute(
        "INSERT INTO packs(source,name,created_at) VALUES('lib',?1,?2)",
        params![name, now()],
    )?;
    Ok(c.last_insert_rowid())
}

/// Ajoute ou met à jour un fichier ; les champs corrigés à la main sont conservés.
pub fn upsert(c: &Connection, pack: i64, root: &str, f: &Found) -> rusqlite::Result<()> {
    let (folder, filename) = f.rel.rsplit_once('/').unwrap_or(("", &f.rel));
    let (name, ext) = filename.rsplit_once('.').unwrap_or((filename, ""));
    // Pour un pack importé, le premier niveau est son identifiant : on l'ignore.
    let meta_path = if root == "up" {
        f.rel.split_once('/').map(|x| x.1).unwrap_or(&f.rel)
    } else {
        &f.rel
    };
    let meta_path = if root == "up" { format!("pack/{meta_path}") } else { meta_path.to_string() };
    let (pack_name, pack_genre): (String, String) = c
        .prepare_cached("SELECT name,genre FROM packs WHERE id=?1")?
        .query_row([pack], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let m = meta::parse(&meta::sorting_path(&pack_name, &f.rel));
    let ext = ext.to_ascii_lowercase();
    let family = formats::family(&ext).unwrap_or("audio");
    let kind = m.kind.filter(|_| family == "audio");
    let plugins = match family {
        "preset" => plugin_list(formats::plugin_from_path(&meta_path, &ext).as_slice()),
        _ => String::new(),
    };
    let genre = meta::sample_genre(&pack_name, &pack_genre, f.rel.split_once('/').map_or(f.rel.as_str(), |x| x.1));
    let tags = if m.tags.is_empty() { String::new() } else { format!(",{},", m.tags.join(",")) };
    c.execute(
        "INSERT INTO samples(pack_id,root,rel_path,folder,filename,name,ext,size,mtime,
            bpm,bpm_src,key_note,key_mode,key_src,kind,kind_src,category,tags,added_at,family,plugins,genre)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22)
         ON CONFLICT(root,rel_path) DO UPDATE SET size=?8, mtime=?9, status=0, missing=0,
            bpm=CASE WHEN bpm_src='user' THEN bpm ELSE ?10 END,
            bpm_src=CASE WHEN bpm_src='user' THEN bpm_src ELSE ?11 END,
            key_note=CASE WHEN key_src='user' THEN key_note ELSE ?12 END,
            key_mode=CASE WHEN key_src='user' THEN key_mode ELSE ?13 END,
            key_src=CASE WHEN key_src='user' THEN key_src ELSE ?14 END,
            kind=CASE WHEN kind_src='user' THEN kind ELSE ?15 END,
            kind_src=CASE WHEN kind_src='user' THEN kind_src ELSE ?16 END,
            category=CASE WHEN category_src='user' THEN category ELSE ?17 END,
            tags=CASE WHEN tags_src='user' THEN tags ELSE ?18 END,
            family=?20, genre=?22, info='', artist='',
            plugins=CASE WHEN plugins_src='user' THEN plugins ELSE ?21 END",
        params![
            pack,
            root,
            f.rel,
            folder,
            filename,
            name,
            ext,
            f.size,
            f.mtime,
            m.bpm,
            m.bpm.map(|_| "file"),
            m.key.map(|k| k.0),
            m.key.map(|k| if k.1 { "min" } else { "maj" }),
            m.key.map(|_| "file"),
            kind,
            kind.map(|_| "file"),
            m.category,
            tags,
            now(),
            family,
            plugins,
            genre
        ],
    )?;
    Ok(())
}

/// Un dossier posé dans le dossier principal et pas encore analysé est indexé avant toute
/// comparaison. Vrai s'il vient de l'être.
pub fn adopt(app: &App, name: &str) -> anyhow::Result<bool> {
    let Some(folder) = clean_component(name) else { return Ok(false) };
    let dir = app.library_dir().join(&folder);
    if !dir.is_dir() {
        return Ok(false);
    }
    let known = |c: &Connection| -> rusqlite::Result<bool> {
        let lib: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM packs WHERE source='lib' AND name=?1)", [&folder], |r| r.get(0))?;
        Ok(lib || storage::owned(c)?.contains(&dir))
    };
    if known(&app.db.lock().unwrap())? {
        return Ok(false);
    }
    let _library = app.scan.library.lock().unwrap();
    let (found, _, _) = walk(&dir);
    let mut c = app.db.lock().unwrap();
    if found.is_empty() || known(&c)? {
        return Ok(false);
    }
    let tx = c.transaction()?;
    let id = lib_pack(&tx, &folder)?;
    for f in found {
        upsert(&tx, id, "lib", &Found { rel: format!("{folder}/{}", f.rel), ..f })?;
    }
    tx.commit()?;
    Ok(true)
}

fn index_library(app: &App, prune_all: bool) -> anyhow::Result<()> {
    let _library = app.scan.library.lock().unwrap();
    let dir = app.library_dir();
    if !dir.is_dir() {
        eprintln!("scan: dossier principal introuvable : {}", dir.display());
        return Ok(());
    }
    let (mut found, mut images, complete) = walk(&dir);
    let present = !found.is_empty();
    let mut c = app.db.lock().unwrap();
    // Lu après le parcours : un import terminé entre-temps est déjà noté.
    let owned = storage::owned(&c)?;
    let imported = |rel: &str| dir.join(rel).ancestors().any(|a| owned.contains(a));
    found.retain(|f| !imported(&f.rel));
    images.retain(|i| !imported(&i.0));
    let mut known: HashMap<String, (i64, i64, i64)> = c
        .prepare("SELECT rel_path,id,size,mtime FROM samples WHERE root='lib'")?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?
        .collect::<Result<_, _>>()?;
    let tx = c.transaction()?;
    for f in &found {
        if let Some((_, size, mtime)) = known.remove(&f.rel) {
            if size == f.size && mtime == f.mtime {
                continue;
            }
        }
        let pack = f.rel.split_once('/').map(|x| x.0).unwrap_or("Divers");
        let id = lib_pack(&tx, pack)?;
        upsert(&tx, id, "lib", f)?;
    }
    // Un volume Docker non monté apparaît vide : ne rien effacer dans ce cas.
    if prune_all || (complete && present) {
        for (id, _, _) in known.values() {
            projects::carry_over(&tx, *id)?;
            tx.execute("DELETE FROM samples WHERE id=?1", [id])?;
        }
        tx.execute(
            "DELETE FROM packs WHERE source='lib' AND id NOT IN (SELECT pack_id FROM samples)",
            [],
        )?;
    }
    lib_covers(&tx, &images)?;
    tx.commit()?;
    Ok(())
}

fn lib_covers(c: &Connection, images: &[(String, u64)]) -> rusqlite::Result<()> {
    let mut by_pack: HashMap<&str, Vec<(&str, u64)>> = HashMap::new();
    for (rel, size) in images {
        if let Some((pack, inside)) = rel.split_once('/') {
            by_pack.entry(pack).or_default().push((inside, *size));
        }
    }
    let packs: Vec<(i64, String)> = c
        .prepare("SELECT id,name FROM packs WHERE source='lib'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, name) in packs {
        let cover = by_pack.get(name.as_str()).and_then(|v| covers::best(v.iter().copied())).unwrap_or("");
        c.execute("UPDATE packs SET cover=?1 WHERE id=?2 AND cover<>?1", params![cover, id])?;
    }
    Ok(())
}

/// Note les fichiers que le disque n'a plus : ils sont masqués sans rien perdre et reparaissent avec
/// le fichier.
pub fn check_presence(app: &App) -> anyhow::Result<()> {
    let _library = app.scan.library.lock().unwrap();
    let known: Vec<(i64, String, String, bool)> = app
        .db
        .lock()
        .unwrap()
        .prepare("SELECT id,root,rel_path,missing FROM samples")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let changed: Vec<(i64, bool)> = known
        .iter()
        .filter_map(|(id, root, rel, missing)| {
            let gone = !storage::file_path(app, root, rel).is_file();
            (gone != *missing).then_some((*id, gone))
        })
        .collect();
    let mut c = app.db.lock().unwrap();
    let tx = c.transaction()?;
    for (id, gone) in changed {
        tx.execute("UPDATE samples SET missing=?2 WHERE id=?1", params![id, gone])?;
    }
    tx.commit()?;
    Ok(())
}

fn analyze_pending(app: &App) {
    let pending: Vec<(i64, String, String, String, String)> = {
        let c = app.db.lock().unwrap();
        // Les fichiers absents restent en attente jusqu'à leur retour. Tenter de les décoder
        // produisait une erreur et une tentative de réparation pour chacun d'eux à chaque scan.
        let mut st = match c.prepare("SELECT id,root,rel_path,family,ext FROM samples WHERE status=0 AND missing=0") {
            Ok(s) => s,
            Err(e) => return eprintln!("analyse: {e}"),
        };
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    };
    app.scan.total.store(pending.len(), SeqCst);
    app.scan.done.store(0, SeqCst);
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map(|n| n.get() / 2).unwrap_or(2).clamp(1, 8);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some((id, root, rel, family, ext)) = pending.get(next.fetch_add(1, SeqCst)) {
                    let path: PathBuf = storage::file_path(app, root, rel);
                    let done = if family == "audio" {
                        analyze_one(app, *id, &path)
                    } else {
                        inspect_one(app, *id, &path, rel, ext)
                    };
                    if let Err(e) = done {
                        // Disparu en cours de route (disque débranché) : absent, pas illisible.
                        let present = path.is_file();
                        if present {
                            eprintln!("analyse {rel}: {e:#}");
                        }
                        let state = if present { "status=2" } else { "missing=1" };
                        let c = app.db.lock().unwrap();
                        let _ = c.execute(&format!("UPDATE samples SET {state} WHERE id=?1"), [id]);
                    }
                    app.scan.done.fetch_add(1, SeqCst);
                }
            });
        }
    });
}

fn inspect_one(app: &App, id: i64, path: &Path, rel: &str, ext: &str) -> anyhow::Result<()> {
    let info = std::panic::catch_unwind(|| formats::inspect(path, rel, ext))
        .map_err(|_| anyhow::anyhow!("lecture interrompue"))??;
    // Le tempo écrit dans un projet fait foi ; ailleurs le nom du fichier prime.
    let exact = ext == "flp" || info.project;
    app.db.lock().unwrap().execute(
        "UPDATE samples SET status=1, duration=?2, info=?3,
            plugins=CASE WHEN plugins_src='user' OR ?4='' THEN plugins ELSE ?4 END,
            bpm_src=CASE WHEN ?5 IS NOT NULL AND (bpm IS NULL OR (?6 AND IFNULL(bpm_src,'')<>'user')) THEN 'file' ELSE bpm_src END,
            bpm=CASE WHEN ?5 IS NOT NULL AND (bpm IS NULL OR (?6 AND IFNULL(bpm_src,'')<>'user')) THEN ?5 ELSE bpm END,
            key_src=CASE WHEN key_note IS NULL AND ?7 IS NOT NULL THEN 'file' ELSE key_src END,
            key_mode=CASE WHEN key_note IS NULL THEN ?8 ELSE key_mode END,
            key_note=COALESCE(key_note,?7),
            artist=?9,
            family=CASE WHEN ?10 OR family='archive' AND EXISTS(
                SELECT 1 FROM project_meta m WHERE m.sample_id=?1 AND m.artist<>'') THEN 'project' ELSE family END
         WHERE id=?1",
        params![
            id,
            info.duration,
            info.detail,
            plugin_list(&info.plugins),
            info.bpm,
            exact,
            info.key.map(|k| k.0),
            info.key.map(|k| if k.1 { "min" } else { "maj" }),
            info.artist,
            info.project,
        ],
    )?;
    Ok(())
}

fn analyze_one(app: &App, id: i64, path: &Path) -> anyhow::Result<()> {
    type Row = (Option<f64>, Option<i64>, Option<String>, String, i64);
    let (bpm, key_note, kind, category, size): Row = app.db.lock().unwrap().query_row(
        "SELECT bpm,key_note,kind,category,size FROM samples WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let copies = app.cfg.data_dir.join("preview");
    let (d, playable) = match analyze::decode_safe(path) {
        Ok(d) if !analyze::rare(path) => {
            // L'écoute convertie est préparée ici pour partir sans attendre.
            if analyze::needs_conversion(path) {
                if let Err(e) = analyze::playable_copy(&copies, id, size, path) {
                    eprintln!("conversion {} : {e:#}", path.display());
                }
            }
            (d, 0)
        }
        // Original illisible : une copie réparée prend sa place, le fichier n'est pas modifié.
        native => {
            let copy = analyze::playable_copy(&copies, id, size, path).map_err(|e| match native {
                Err(first) => anyhow::anyhow!("{first:#} ; réparation impossible : {e:#}"),
                Ok(_) => e,
            })?;
            (analyze::decode_safe(&copy)?, 2)
        }
    };
    // Un décodeur qui panique sur un fichier corrompu ne doit pas arrêter le scan.
    let (d, new_bpm, new_key, new_kind) = std::panic::catch_unwind(move || {
        let duration = d.frames as f64 / f64::from(d.sample_rate);
        let new_kind = kind.is_none().then(|| meta::kind_from_duration(duration, &category));
        let is_loop = kind.as_deref().or(new_kind) == Some("loop");
        let new_bpm = (bpm.is_none() && is_loop)
            .then(|| analyze::detect_bpm(&d.mono, d.sample_rate))
            .flatten();
        let new_key = key_note.is_none().then(|| analyze::find_key(&d.mono, d.sample_rate, is_loop, &category)).flatten();
        anyhow::Ok((d, new_bpm, new_key, new_kind))
    })
    .map_err(|_| anyhow::anyhow!("décodage interrompu"))??;

    let c = app.db.lock().unwrap();
    c.execute(
        "UPDATE samples SET status=1, duration=?2, sample_rate=?3, channels=?4, bit_depth=?5, peaks=?6,
            bpm=COALESCE(bpm,?7), bpm_src=CASE WHEN bpm IS NULL AND ?7 IS NOT NULL THEN 'audio' ELSE bpm_src END,
            key_src=CASE WHEN key_note IS NULL AND ?8 IS NOT NULL THEN 'audio' ELSE key_src END,
            key_mode=CASE WHEN key_note IS NULL THEN ?9 ELSE key_mode END,
            key_note=COALESCE(key_note,?8),
            kind_src=CASE WHEN kind IS NULL THEN 'audio' ELSE kind_src END,
            kind=COALESCE(kind,?10), playable=?11
         WHERE id=?1",
        params![
            id,
            d.frames as f64 / f64::from(d.sample_rate),
            d.sample_rate,
            d.channels,
            d.bit_depth,
            d.peaks,
            new_bpm,
            new_key.map(|k| k.0),
            new_key.and_then(|k| k.1).map(|minor| if minor { "min" } else { "maj" }),
            new_kind,
            playable
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_import_waits_until_its_file_returns() {
        let base = std::env::temp_dir().join(format!("legabrowser-scan-{}", crate::auth::random_token()));
        let pack_dir = base.join("library").join("Kit");
        let data_dir = base.join("data");
        std::fs::create_dir_all(&pack_dir).unwrap();
        std::fs::create_dir_all(data_dir.join("preview")).unwrap();
        let cfg = crate::Config {
            library_dir: base.join("library"),
            data_dir: data_dir.clone(),
            allow_registration: true,
            secure_cookie: false,
            max_upload: 1 << 20,
            ignore_ip_rules: false,
        };
        let app = App::new(cfg, crate::db::open(&data_dir.join("legasplice.db")).unwrap());
        let id = {
            let c = app.db.lock().unwrap();
            c.execute(
                "INSERT INTO packs(source,name,created_at,dir) VALUES('up','Kit',0,?1)",
                [pack_dir.to_string_lossy().as_ref()],
            )
            .unwrap();
            let id = c.last_insert_rowid();
            upsert(&c, id, "up", &Found { rel: format!("{id}/kick.wav"), size: 8_864, mtime: 0 }).unwrap();
            id
        };

        check_presence(&app).unwrap();
        analyze_pending(&app);
        let state: (i64, i64) = app.db.lock().unwrap().query_row(
            "SELECT status,missing FROM samples WHERE pack_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap();
        assert_eq!(state, (0, 1));
        assert_eq!(app.scan.total.load(SeqCst), 0);

        let spec = hound::WavSpec {
            channels: 1, sample_rate: 44_100, bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(pack_dir.join("kick.wav"), spec).unwrap();
        for _ in 0..4_410 {
            writer.write_sample(0i16).unwrap();
        }
        writer.finalize().unwrap();
        check_presence(&app).unwrap();
        analyze_pending(&app);
        let state: (i64, i64) = app.db.lock().unwrap().query_row(
            "SELECT status,missing FROM samples WHERE pack_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap();
        assert_eq!(state, (1, 0));
        assert_eq!(app.scan.total.load(SeqCst), 1);

        drop(app);
        std::fs::remove_dir_all(base).unwrap();
    }
}
