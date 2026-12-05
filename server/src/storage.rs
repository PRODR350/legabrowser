//! Les packs importés sont rangés dans le dossier principal (/library avec Docker), un dossier par pack.

use crate::auth::random_token;
use crate::error::{bad, Res};
use crate::packs::clean_component;
use crate::App;
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

// Le point initial le cache à l'analyse.
const WAITING: &str = ".envois";

/// Dossier d'attente d'un envoi, sur le disque de destination pour ne l'écrire qu'une fois.
pub fn staging(app: &App) -> Res<PathBuf> {
    let library = app.library_dir();
    if !library.is_dir() {
        return Err(bad("Dossier des samples introuvable sur le serveur"));
    }
    Ok(library.join(WAITING).join(random_token()))
}

/// Envoi reçu par morceaux : un fichier d'attente par compte et par envoi.
pub fn stream(app: &App, user: i64, upload: &str) -> Res<PathBuf> {
    if upload.len() != 32 || !upload.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("Envoi invalide"));
    }
    Ok(staging(app)?.with_file_name(format!("flux-{user}-{upload}")))
}

/// Efface les envois par morceaux abandonnés depuis deux jours.
pub fn forget_streams(app: &App) {
    let Ok(entries) = std::fs::read_dir(app.library_dir().join(WAITING)) else { return };
    for entry in entries.filter_map(Result::ok) {
        let stale = entry.file_name().to_string_lossy().starts_with("flux-")
            && entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() > 172_800));
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Dossier libre pour un nouveau pack.
pub fn new_dir(library: &Path, name: &str, id: i64) -> PathBuf {
    let stem: String = clean_component(name).unwrap_or_default().chars().take(80).collect();
    let stem = stem.trim_end_matches(['.', ' ']);
    let stem = if stem.is_empty() { format!("pack {id}") } else { stem.to_string() };
    std::iter::once(library.join(&stem))
        .chain((2..).map(|i| library.join(format!("{stem} ({i})"))))
        .find(|p| !p.exists())
        .unwrap()
}

/// Dossiers des packs importés : l'analyse du dossier principal les laisse de côté.
pub fn owned(c: &Connection) -> rusqlite::Result<HashSet<PathBuf>> {
    c.prepare("SELECT dir FROM packs WHERE dir<>''")?
        .query_map([], |r| r.get::<_, String>(0).map(PathBuf::from))?
        .collect()
}

/// Dossier d'un pack importé ; sans `dir`, il date des imports gardés dans les données du serveur.
/// Verrouille la base.
pub fn pack_dir(app: &App, id: i64) -> PathBuf {
    app.db
        .lock()
        .unwrap()
        .query_row("SELECT dir FROM packs WHERE id=?1", [id], |r| r.get::<_, String>(0))
        .ok()
        .filter(|d| !d.is_empty())
        .map_or_else(|| app.cfg.data_dir.join("uploads").join(id.to_string()), PathBuf::from)
}

/// Chemin d'un fichier indexé. Pour un import, le premier niveau de `rel` est l'identifiant du pack.
/// Verrouille la base.
pub fn file_path(app: &App, root: &str, rel: &str) -> PathBuf {
    if root != "up" {
        return app.library_dir().join(rel);
    }
    match rel.split_once('/').and_then(|(id, inside)| Some((id.parse().ok()?, inside))) {
        Some((id, inside)) => pack_dir(app, id).join(inside),
        None => app.cfg.data_dir.join("uploads").join(rel),
    }
}

/// Renomme, ou copie puis efface quand la source et la destination sont sur deux disques.
pub fn move_path(from: &Path, to: &Path) -> io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_tree(from, to)?;
    if from.is_dir() { std::fs::remove_dir_all(from) } else { std::fs::remove_file(from) }
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    for entry in walkdir::WalkDir::new(from) {
        let entry = entry.map_err(io::Error::from)?;
        let rel = entry.path().strip_prefix(from).map_err(io::Error::other)?;
        let target = if rel.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rel) };
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(target)?;
        } else {
            // Pas `fs::copy` : certains disques refusent la recopie des droits.
            io::copy(&mut std::fs::File::open(entry.path())?, &mut std::fs::File::create(target)?)?;
        }
    }
    Ok(())
}

/// Au démarrage : vide les envois interrompus et range dans le dossier principal les packs encore
/// gardés dans les données du serveur.
pub fn startup(app: &App) {
    let library = app.library_dir();
    let waiting = library.join(WAITING);
    let _ = std::fs::remove_dir_all(&waiting);
    let packs: Vec<(i64, String)> = {
        let c = app.db.lock().unwrap();
        c.prepare("SELECT id,name FROM packs WHERE source='up' AND dir='' ORDER BY id")
            .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default()
    };
    for (id, name) in packs {
        let old = app.cfg.data_dir.join("uploads").join(id.to_string());
        if !library.is_dir() || !old.is_dir() {
            continue;
        }
        println!("Rangement de « {name} » dans {}", library.display());
        if let Err(e) = relocate(app, id, &old, &waiting.join(id.to_string()), &new_dir(&library, &name, id)) {
            eprintln!("rangement: « {name} » reste dans les données du serveur : {e}");
        }
    }
}

// L'original n'est effacé qu'une fois la copie complète et notée dans la base.
fn relocate(app: &App, id: i64, old: &Path, waiting: &Path, dest: &Path) -> anyhow::Result<()> {
    copy_tree(old, waiting)?;
    std::fs::rename(waiting, dest)?;
    let kept = dest.to_string_lossy().into_owned();
    app.db.lock().unwrap().execute("UPDATE packs SET dir=?2 WHERE id=?1", params![id, kept])?;
    std::fs::remove_dir_all(old)?;
    Ok(())
}
