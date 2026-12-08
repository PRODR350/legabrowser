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

/// Dossier libre pour un nouveau pack : absent, ou sans autre chose que des images (reste d'un ancien).
pub fn new_dir(library: &Path, name: &str, id: i64) -> PathBuf {
    let stem: String = clean_component(name).unwrap_or_default().chars().take(80).collect();
    let stem = stem.trim_end_matches(['.', ' ']);
    let stem = if stem.is_empty() { format!("pack {id}") } else { stem.to_string() };
    std::iter::once(library.join(&stem))
        .chain((2..).map(|i| library.join(format!("{stem} ({i})"))))
        .find(|p| is_free(p))
        .unwrap()
}

pub fn is_free(path: &Path) -> bool {
    !path.exists()
        || (path.is_dir()
            && walkdir::WalkDir::new(path)
                .into_iter()
                .all(|e| {
                    e.is_ok_and(|e| {
                        let name = Path::new(e.file_name());
                        !e.file_type().is_file() || !crate::formats::kept(name) || crate::covers::is_image(name)
                    })
                }))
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

/// Où un pack est rangé : son chemin sous le dossier principal (vide : à sa racine), s'il y est,
/// et le chemin à montrer, traduit en celui de la machine du serveur quand il est connu.
pub fn place(library: &Path, data: &Path, host: &str, source: &str, name: &str, dir: &str, id: i64) -> (Option<String>, String) {
    let folder = match (source, dir) {
        // Les fichiers posés à la racine forment un pack sans dossier à lui.
        ("lib", _) => library.join(name),
        (_, "") => data.join("uploads").join(id.to_string()),
        (_, dir) => PathBuf::from(dir),
    };
    let folder = if source == "lib" && !folder.is_dir() { library.to_path_buf() } else { folder };
    let Ok(inside) = folder.strip_prefix(library) else { return (None, folder.display().to_string()) };
    let rel = inside.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("/");
    if host.is_empty() {
        return (Some(rel), folder.display().to_string());
    }
    let sep = if host.contains('\\') { "\\" } else { "/" };
    let base = host.trim_end_matches(['/', '\\']);
    let shown = match (rel.is_empty(), base.is_empty()) {
        (true, true) => host.to_string(),
        (true, false) => base.to_string(),
        (false, _) => format!("{base}{sep}{}", rel.replace('/', sep)),
    };
    (Some(rel), shown)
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
    if let Err(e) = recover_tidy_dirs(app, &library) {
        eprintln!("rangement: récupération des dossiers temporaires impossible : {e}");
    }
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

/// Une ancienne opération de rangement pouvait renommer un pack importé en `.tri-ID` sans
/// actualiser son chemin. On ne récupère le dossier temporaire que si aucun sample indexé
/// ne se trouve dans l'ancien dossier : un pack réparti entre les deux exige un rangement manuel.
fn recover_tidy_dirs(app: &App, library: &Path) -> rusqlite::Result<()> {
    let c = app.db.lock().unwrap();
    let packs: Vec<(i64, String)> = c
        .prepare("SELECT id,dir FROM packs WHERE source='up' AND dir<>''")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut samples = c.prepare("SELECT rel_path FROM samples WHERE pack_id=?1 AND root='up'")?;
    for (id, stored) in packs {
        let current = PathBuf::from(&stored);
        if current.parent() != Some(library) {
            continue;
        }
        let aside = library.join(format!(".tri-{id}"));
        if !aside.is_dir() {
            continue;
        }
        let rels: Vec<String> = samples.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        let (mut in_current, mut in_aside) = (false, false);
        for inside in rels.iter().filter_map(|rel| rel.split_once('/').map(|(_, inside)| inside)) {
            in_current |= current.join(inside).is_file();
            in_aside |= aside.join(inside).is_file();
        }
        if in_current && in_aside {
            eprintln!(
                "rangement: pack importé {id} réparti entre {} et {} ; récupération automatique ignorée",
                current.display(), aside.display(),
            );
        } else if in_aside && !in_current {
            c.execute(
                "UPDATE packs SET dir=?2 WHERE id=?1 AND dir=?3",
                params![id, aside.to_string_lossy(), stored],
            )?;
        }
    }
    Ok(())
}

// L'original n'est effacé qu'une fois la copie complète et notée dans la base.
fn relocate(app: &App, id: i64, old: &Path, waiting: &Path, dest: &Path) -> anyhow::Result<()> {
    copy_tree(old, waiting)?;
    move_path(waiting, dest)?;
    let kept = dest.to_string_lossy().into_owned();
    app.db.lock().unwrap().execute("UPDATE packs SET dir=?2 WHERE id=?1", params![id, kept])?;
    std::fs::remove_dir_all(old)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::place;
    use std::path::Path;

    #[test]
    fn a_pack_is_shown_where_it_sits() {
        let (lib, data) = (Path::new("/library"), Path::new("/data"));
        let dir = lib.join("Kit (2)");
        let dir = dir.to_str().unwrap();
        let up = |host: &str, dir: &str| place(lib, data, host, "up", "Kit", dir, 7);
        assert_eq!(up("", dir), (Some("Kit (2)".into()), dir.to_string()));
        assert_eq!(up("/DATA/Media/Samples/", dir), (Some("Kit (2)".into()), "/DATA/Media/Samples/Kit (2)".into()));
        assert_eq!(up("D:\\Samples", dir).1, "D:\\Samples\\Kit (2)");
        assert_eq!(up("/", dir).1, "/Kit (2)");
        // Resté dans les données du serveur : ni dossier à ouvrir, ni traduction.
        assert_eq!(up("/DATA", "").0, None);
        // Les fichiers à la racine forment un pack sans dossier.
        assert_eq!(place(lib, data, "/DATA/Samples", "lib", "Divers", "", 1), (Some(String::new()), "/DATA/Samples".into()));
    }

    #[test]
    fn startup_recovers_an_import_left_in_a_tidy_directory() {
        let base = std::env::temp_dir().join(format!("legabrowser-tidy-{}", crate::auth::random_token()));
        let library = base.join("library");
        let data = base.join("data");
        let old = library.join("Kit");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let cfg = crate::Config {
            library_dir: library.clone(), data_dir: data.clone(), allow_registration: true,
            secure_cookie: false, max_upload: 1 << 20, ignore_ip_rules: false,
        };
        let app = crate::App::new(cfg, crate::db::open(&data.join("legasplice.db")).unwrap());
        let id = {
            let c = app.db.lock().unwrap();
            c.execute(
                "INSERT INTO packs(source,name,created_at,dir) VALUES('up','Kit',0,?1)",
                [old.to_string_lossy().as_ref()],
            ).unwrap();
            c.last_insert_rowid()
        };
        let aside = library.join(format!(".tri-{id}"));
        std::fs::create_dir_all(&aside).unwrap();
        std::fs::write(aside.join("kick.wav"), b"audio").unwrap();
        std::fs::write(old.join("raised.wav"), b"other pack").unwrap();
        crate::scan::upsert(
            &app.db.lock().unwrap(), id, "up",
            &crate::scan::Found { rel: format!("{id}/kick.wav"), size: 5, mtime: 0 },
        ).unwrap();

        super::startup(&app);
        assert_eq!(super::pack_dir(&app, id), aside);
        assert!(super::file_path(&app, "up", &format!("{id}/kick.wav")).is_file());

        drop(app);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn startup_does_not_rebind_an_import_split_between_directories() {
        let base = std::env::temp_dir().join(format!("legabrowser-tidy-{}", crate::auth::random_token()));
        let library = base.join("library");
        let data = base.join("data");
        let old = library.join("Kit");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let cfg = crate::Config {
            library_dir: library.clone(), data_dir: data.clone(), allow_registration: true,
            secure_cookie: false, max_upload: 1 << 20, ignore_ip_rules: false,
        };
        let app = crate::App::new(cfg, crate::db::open(&data.join("legasplice.db")).unwrap());
        let id = {
            let c = app.db.lock().unwrap();
            c.execute(
                "INSERT INTO packs(source,name,created_at,dir) VALUES('up','Kit',0,?1)",
                [old.to_string_lossy().as_ref()],
            ).unwrap();
            c.last_insert_rowid()
        };
        let aside = library.join(format!(".tri-{id}"));
        std::fs::create_dir_all(&aside).unwrap();
        std::fs::write(old.join("new.wav"), b"new").unwrap();
        std::fs::write(aside.join("old.wav"), b"old").unwrap();
        for rel in [format!("{id}/new.wav"), format!("{id}/old.wav")] {
            crate::scan::upsert(
                &app.db.lock().unwrap(), id, "up",
                &crate::scan::Found { rel, size: 3, mtime: 0 },
            ).unwrap();
        }

        super::startup(&app);
        assert_eq!(super::pack_dir(&app, id), old);
        assert!(super::file_path(&app, "up", &format!("{id}/new.wav")).is_file());
        assert!(aside.join("old.wav").is_file());

        drop(app);
        std::fs::remove_dir_all(base).unwrap();
    }
}
