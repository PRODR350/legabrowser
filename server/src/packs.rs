//! Packs partagés : liste, import (fichiers, dossiers, ZIP), export ZIP.

use crate::auth::{random_token, User};
use crate::covers;
use crate::db::{self, now};
use crate::dedup;
use crate::layout;
use crate::meta;
use crate::error::{bad, forbidden, not_found, AppError, Res};
use crate::formats;
use crate::policy::{audit, Origin};
use crate::projects;
use crate::samples::{attachment, note_download, serve};
use crate::scan::{self, Found};
use crate::search::Sql;
use crate::storage;
use crate::unpack::{self, Unpacker};
use crate::Shared;
use axum::body::Bytes;
use axum::extract::{Multipart, Path, Query, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, OptionalExtension};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, SeekFrom, Write};
use std::path::{Path as FsPath, PathBuf};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

pub const MAX_ENTRIES: usize = 100_000;

/// Dossier de métadonnées que macOS glisse dans ses archives.
pub fn is_mac_junk(name: &str) -> bool {
    name.eq_ignore_ascii_case("__MACOSX") || name.eq_ignore_ascii_case("_MACOSX")
}

/// Nom sûr pour Windows et Linux.
pub fn clean_component(s: &str) -> Option<String> {
    let s: String = s
        .chars()
        .map(|c| if c.is_control() || "<>:\"|?*\\/".contains(c) { '_' } else { c })
        .collect();
    let s = s.trim().trim_end_matches(['.', ' ']);
    if s.is_empty() || s.starts_with('.') || is_mac_junk(s) {
        return None;
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    let s: String = s.chars().take(150).collect();
    Some(if reserved { format!("_{s}") } else { s })
}

pub fn clean_path(raw: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in raw.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        out.push(clean_component(part)?);
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

pub fn unique(path: PathBuf) -> PathBuf {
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

/// Constructeur affiché : celui saisi, sinon un constructeur répertorié cité dans le nom, sinon le
/// début d'un nom « Constructeur - Pack ».
pub fn maker(typed: &str, name: &str, known: &[Vendor]) -> String {
    if !typed.is_empty() {
        return typed.to_string();
    }
    let name_words = padded(name);
    known
        .iter()
        .flat_map(|v| v.keys.iter().filter(|k| name_words.contains(k.as_str())).map(move |k| (k.len(), &v.name)))
        .max_by_key(|found| found.0)
        .map(|found| found.1.clone())
        .unwrap_or_else(|| name.split_once(" - ").map_or("", |x| x.0.trim()).to_string())
}

/// Les mots d'un nom, en minuscules et encadrés d'espaces : seul un mot entier correspond.
fn padded(s: &str) -> String {
    let words: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    format!(" {} ", words.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub struct Vendor {
    pub name: String,
    keys: Vec<String>,
}

pub fn vendors(c: &rusqlite::Connection) -> rusqlite::Result<Vec<Vendor>> {
    c.prepare("SELECT name,aliases FROM vendors")?
        .query_map([], |r| {
            let (name, aliases): (String, String) = (r.get(0)?, r.get(1)?);
            let keys = std::iter::once(name.as_str())
                .chain(aliases.split(','))
                .map(padded)
                .filter(|k| k.trim().chars().count() >= 3)
                .collect();
            Ok(Vendor { name, keys })
        })?
        .collect()
}

/// Les trois genres les plus fréquents dans les noms de chaque pack.
pub fn detected_genres(c: &rusqlite::Connection) -> rusqlite::Result<HashMap<i64, Vec<String>>> {
    let mut genres: HashMap<i64, Vec<String>> = HashMap::new();
    let mut st = c.prepare("SELECT pack_id,genre FROM samples WHERE genre<>'' GROUP BY pack_id,genre ORDER BY COUNT(*) DESC")?;
    let mut found = st.query([])?;
    while let Some(r) = found.next()? {
        let list = genres.entry(r.get(0)?).or_default();
        if list.len() < 3 {
            list.push(r.get(1)?);
        }
    }
    Ok(genres)
}

pub async fn list(State(app): State<Shared>, user: User) -> Res<Json<Vec<serde_json::Value>>> {
    let sql = Sql::visible(&user);
    // Lus avant de verrouiller la base : `library_dir` la verrouille aussi.
    let (library, host) = (app.library_dir(), app.policy().library_host_path.clone());
    let c = app.db.lock().unwrap();
    let genres = detected_genres(&c)?;
    let known = vendors(&c)?;
    let rows = c
        .prepare(&format!(
            "SELECT p.id,p.name,p.description,p.genre,p.source,p.visibility,u.username,p.owner_id,
                    COUNT(s.id),IFNULL(SUM(s.size),0),p.created_at,p.cover<>'',
                    IFNULL(SUM(s.family='audio'),0),IFNULL(SUM(s.family='preset'),0),p.vendor,p.dir
             FROM packs p LEFT JOIN users u ON u.id=p.owner_id LEFT JOIN samples s ON s.pack_id=p.id
             WHERE {} GROUP BY p.id ORDER BY p.name COLLATE NOCASE",
            sql.where_sql()
        ))?
        .query_map(params_from_iter(sql.params), |r| {
            let owner: Option<i64> = r.get(7)?;
            let typed: String = r.get(3)?;
            let shown: Vec<String> = if typed.is_empty() {
                genres.get(&r.get(0)?).cloned().unwrap_or_default()
            } else {
                typed.split(',').map(str::trim).filter(|g| !g.is_empty()).map(str::to_string).collect()
            };
            let (name, vendor): (String, String) = (r.get(1)?, r.get(14)?);
            // L'emplacement sur le serveur ne regarde que ceux qui peuvent modifier le pack.
            let (folder, path) = if user.may_edit(owner) {
                let (source, dir): (String, String) = (r.get(4)?, r.get(15)?);
                let (folder, path) = storage::place(&library, &app.cfg.data_dir, &host, &source, &name, &dir, r.get(0)?);
                (folder, Some(path))
            } else {
                (None, None)
            };
            Ok(serde_json::json!({
                "folder": folder, "path": path,
                "id": r.get::<_, i64>(0)?, "name": name, "vendor": vendor, "maker": maker(&vendor, &name, &known),
                "description": r.get::<_, String>(2)?, "genre": typed, "genres": shown,
                "source": r.get::<_, String>(4)?, "visibility": r.get::<_, String>(5)?,
                "owner": r.get::<_, Option<String>>(6)?,
                "count": r.get::<_, i64>(8)?, "size": r.get::<_, i64>(9)?,
                "created_at": r.get::<_, i64>(10)?,
                "cover": r.get::<_, bool>(11)?, "samples": r.get::<_, i64>(12)?, "presets": r.get::<_, i64>(13)?,
                "editable": user.may_edit(owner),
                "deletable": user.may_delete(owner),
                "mine": owner == Some(user.id),
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(rows))
}

#[derive(Clone)]
struct Upload {
    name: String,
    /// Le nom vient du fichier envoyé, personne ne l'a saisi.
    auto: bool,
    description: String,
    genre: String,
    vendor: String,
    visibility: String,
    /// Pack que la vérification préalable a reconnu.
    target: Option<i64>,
    /// Fichier d'attente d'un envoi par morceaux, effacé une fois publié.
    stream: Option<PathBuf>,
    /// « Importer quand même » : un pack du même nom n'empêche pas d'en créer un autre.
    force: bool,
    /// Une archive à plusieurs packs n'est découpée que sur demande.
    split: bool,
    /// « Projets de » : le compte à qui les projets envoyés reviennent. Vide : détection.
    projects_of: String,
    /// Archives reçues (nom, taille), pour les reconnaître sans les renvoyer.
    sources: Vec<(String, u64)>,
}

/// Plus gros morceau accepté d'un envoi découpé.
pub const CHUNK: usize = 8 << 20;

fn too_large(limit: u64) -> AppError {
    let message = format!("Envoi trop volumineux : le serveur accepte {} Mo au plus (Admin → Réglages)", limit >> 20);
    AppError(StatusCode::PAYLOAD_TOO_LARGE, message)
}

/// Fichiers d'un envoi, rangés dans son dossier d'attente.
#[derive(Default)]
struct Intake {
    files: usize,
    loose: usize,
    archives: Vec<(PathBuf, PathBuf)>,
}

impl Intake {
    /// Où écrire un fichier reçu ; rien pour un type ignoré.
    fn place(&mut self, staging: &FsPath, rel: Option<PathBuf>, keep_zip: bool) -> Res<Option<PathBuf>> {
        let Some(rel) = rel.filter(|r| formats::kept(r)) else { return Ok(None) };
        self.files += 1;
        if self.files > MAX_ENTRIES {
            return Err(bad("Trop de fichiers"));
        }
        let open = !keep_zip && unpack::is_archive(&rel);
        self.loose += usize::from(!open && scan::is_indexed(&rel));
        // Les archives gardent leur nom : les volumes d'un RAR se retrouvent entre eux.
        let target = unique(staging.join(if open { "archives" } else { "files" }).join(&rel));
        std::fs::create_dir_all(target.parent().unwrap())?;
        if open {
            self.archives.push((target.clone(), rel));
        }
        Ok(Some(target))
    }

    /// Redécoupe un envoi reçu par morceaux : les fichiers y sont mis bout à bout, dans l'ordre annoncé.
    fn unstream(&mut self, stream: &FsPath, manifest: &[(String, u64)], staging: &FsPath, keep_zip: bool, limit: u64) -> Res<()> {
        let total = manifest.iter().fold(0u64, |n, f| n.saturating_add(f.1));
        if total > limit {
            return Err(too_large(limit));
        }
        let incomplete = || bad("Envoi incomplet : relance-le");
        let mut source = File::open(stream).map_err(|_| incomplete())?;
        if source.metadata()?.len() != total {
            return Err(incomplete());
        }
        for (path, size) in manifest {
            let mut part = (&mut source).take(*size);
            match self.place(staging, clean_path(path), keep_zip)? {
                Some(target) => std::io::copy(&mut part, &mut File::create(target)?)?,
                None => std::io::copy(&mut part, &mut std::io::sink())?,
            };
        }
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct Offset {
    offset: u64,
}

/// Reçoit un morceau d'un gros envoi. Un morceau perdu se renvoie ; la réponse dit où reprendre.
pub async fn part(
    State(app): State<Shared>,
    user: User,
    Path(upload): Path<String>,
    Query(at): Query<Offset>,
    body: Bytes,
) -> Res<Json<serde_json::Value>> {
    user.need("upload")?;
    let path = storage::stream(&app, user.id, &upload)?;
    tokio::fs::create_dir_all(path.parent().unwrap()).await?;
    let mut file = tokio::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).await?;
    let mut size = file.metadata().await?.len();
    if at.offset <= size && !body.is_empty() {
        let end = at.offset.saturating_add(body.len() as u64);
        let limit = max_upload(&app);
        if end > limit {
            return Err(too_large(limit));
        }
        file.set_len(at.offset).await?;
        file.seek(SeekFrom::Start(at.offset)).await?;
        file.write_all(&body).await?;
        file.flush().await?;
        size = end;
    }
    Ok(Json(serde_json::json!({ "size": size })))
}

pub fn max_upload(app: &Shared) -> u64 {
    match app.policy().max_upload_mb {
        0 => app.cfg.max_upload,
        mb => mb.saturating_mul(1 << 20),
    }
}

/// Le nom de pack que donne un nom de dossier.
fn folder_name(folder: &str) -> String {
    let words: Vec<&str> = folder.split(['_', '+', ' ']).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(100).collect()
}

/// Une archive qui range ses packs sous des dossiers de genre ou fourre-tout en donne un par pack,
/// chacun à partir du dossier qui tient ses rubriques.
fn unfold(up: &Upload, staging: &FsPath) -> Res<Vec<(Upload, PathBuf)>> {
    let staged = staging.join("files");
    let whole = || Ok(vec![(up.clone(), staged.clone())]);
    if up.sources.is_empty() || up.target.is_some() {
        return whole();
    }
    let files = staged_files(&staged);
    let sounds: Vec<&str> = files.iter().map(|f| f.0.as_str()).filter(|f| scan::is_indexed(FsPath::new(f))).collect();
    let roots = layout::roots(&up.name, sounds.iter().copied(), true);
    let rest = sounds.iter().any(|f| !roots.iter().any(|r| f.strip_prefix(r.path.as_str()).is_some_and(|t| t.starts_with('/'))));
    if roots.is_empty() || !up.split && roots.len() + usize::from(rest) > 1 {
        return whole();
    }
    let mut parts = Vec::new();
    for (i, root) in roots.iter().enumerate() {
        let dir = staging.join(format!("pack-{i}"));
        storage::move_path(&staged.join(&root.path), &dir)?;
        let mut part = up.clone();
        if roots.len() > 1 || up.auto {
            part.name = folder_name(root.name());
        }
        if part.genre.is_empty() {
            part.genre = root.genre.unwrap_or_default().to_string();
        }
        parts.push((part, dir));
    }
    let left = staged_files(&staged);
    if left.iter().any(|f| scan::is_indexed(FsPath::new(&f.0))) {
        parts.push((up.clone(), staged));
    } else {
        // La pochette et les notes posées autour suivent le pack le plus proche.
        for (rel, _) in left {
            let shared = |root: &str| rel.split('/').zip(root.split('/')).take_while(|(a, b)| a == b).count();
            let near = (0..parts.len()).rev().max_by_key(|i| shared(&roots[*i].path)).unwrap_or(0);
            let inside: PathBuf = rel.split('/').skip(shared(&roots[near].path)).collect();
            let target = unique(parts[near].1.join(inside));
            std::fs::create_dir_all(target.parent().unwrap())?;
            storage::move_path(&staged.join(&rel), &target)?;
        }
    }
    Ok(parts)
}

/// Droits de l'envoi : visibilité permise, et « Projets de » vérifié.
fn allowed(app: &Shared, user: &User, mut up: Upload) -> Res<Upload> {
    if !user.can("share") {
        up.visibility = "private".into();
    }
    if !up.projects_of.is_empty() {
        user.need("projects")?;
        up.projects_of = projects::named_account(&app.db.lock().unwrap(), &up.projects_of)?
            .ok_or_else(|| bad("« Projets de » : cette personne n'a pas de compte sur ce serveur"))?;
        if up.visibility == "private" && up.projects_of != user.username {
            return Err(bad(format!("Un envoi privé resterait invisible pour {} : choisis la visibilité « Partagé »", up.projects_of)));
        }
    }
    Ok(up)
}

/// Publie chaque pack de l'envoi et les résume en un seul compte rendu.
fn publish_all(app: &Shared, user: &User, up: &Upload, staging: &FsPath) -> Res<Published> {
    let mut all: Option<Published> = None;
    let mut names = Vec::new();
    for (part, staged) in unfold(up, staging)? {
        let mut done = publish(app, user, &part, &staged)?;
        if done.left == 0 {
            let c = app.db.lock().unwrap();
            for (name, size) in &part.sources {
                c.execute("INSERT OR IGNORE INTO pack_sources(pack_id,name,size) VALUES(?1,?2,?3)", params![done.id, name, *size as i64])?;
            }
        }
        (done.checked, done.missing) = verify(app, done.id)?;
        names.push(done.name.clone());
        match &mut all {
            None => all = Some(done),
            Some(sum) => {
                sum.count += done.count;
                sum.extras += done.extras;
                sum.skipped += done.skipped;
                sum.left += done.left;
                sum.checked += done.checked;
                sum.missing += done.missing;
                sum.existing &= done.existing;
            }
        }
    }
    let mut all = all.ok_or_else(|| bad("Aucun fichier reconnu"))?;
    all.packs = names.len();
    all.name = names.join(", ");
    Ok(all)
}

async fn receive(app: &Shared, user: i64, multipart: &mut Multipart, staging: &FsPath) -> Res<Upload> {
    let visibility = app.policy().default_visibility.clone();
    let mut up = Upload { name: String::new(), auto: false, description: String::new(), genre: String::new(), vendor: String::new(), visibility, target: None, stream: None, force: false, split: false, projects_of: String::new(), sources: Vec::new() };
    let limit = max_upload(app);
    let mut total = 0u64;
    let mut intake = Intake::default();
    let mut keep_zip = false;
    let mut auto_name = false;
    let mut manifest: Vec<(String, u64)> = Vec::new();
    let mut group = String::new();
    let broken = |_| bad("Envoi interrompu ou invalide");
    while let Some(mut field) = multipart.next_field().await.map_err(broken)? {
        match field.name().unwrap_or("") {
            "name" => up.name = field.text().await.map_err(broken)?.trim().chars().take(100).collect(),
            "description" => up.description = field.text().await.map_err(broken)?.trim().chars().take(2000).collect(),
            "genre" => up.genre = field.text().await.map_err(broken)?.trim().chars().take(60).collect(),
            "vendor" => up.vendor = field.text().await.map_err(broken)?.trim().chars().take(60).collect(),
            "visibility" => {
                let typed = field.text().await.map_err(broken)?;
                if typed == "private" || typed == "shared" {
                    up.visibility = typed;
                }
            }
            // Précède les fichiers dans le formulaire.
            "keep_zip" => keep_zip = field.text().await.map_err(broken)? == "1",
            // Le nom vient du fichier envoyé : le dossier racine d'une archive peut le remplacer.
            "auto_name" => auto_name = field.text().await.map_err(broken)? == "1",
            "target" => up.target = field.text().await.map_err(broken)?.parse().ok(),
            "force" => up.force = field.text().await.map_err(broken)? == "1",
            "split" => up.split = field.text().await.map_err(broken)? == "1",
            "projects_of" => up.projects_of = field.text().await.map_err(broken)?.trim().chars().take(100).collect(),
            // Dossier de compilation d'où vient le pack : son nom donne souvent le genre.
            "group" => group = field.text().await.map_err(broken)?.chars().take(200).collect(),
            "stream" => up.stream = Some(storage::stream(app, user, &field.text().await.map_err(broken)?)?),
            "manifest" => {
                let typed = field.text().await.map_err(broken)?;
                manifest = serde_json::from_str(&typed).map_err(|_| bad("Envoi invalide"))?;
            }
            "files" => {
                let rel = field.file_name().and_then(clean_path);
                let Some(target) = intake.place(staging, rel, keep_zip)? else { continue };
                let mut out = tokio::fs::File::create(&target).await?;
                while let Some(chunk) = field.chunk().await.map_err(broken)? {
                    total += chunk.len() as u64;
                    if total > limit {
                        return Err(too_large(limit));
                    }
                    out.write_all(&chunk).await?;
                }
                out.flush().await?;
            }
            _ => {}
        }
    }
    if up.name.is_empty() {
        return Err(bad("Donne un nom au pack"));
    }
    up.auto = auto_name;
    if up.genre.is_empty() {
        up.genre = meta::named_genre(&group).unwrap_or_default().to_string();
    }
    if let Some(stream) = up.stream.clone() {
        let (work, mut taken) = (staging.to_path_buf(), std::mem::take(&mut intake));
        intake = tokio::task::spawn_blocking(move || {
            taken.unstream(&stream, &manifest, &work, keep_zip, limit).map(|()| taken)
        })
        .await??;
    }
    let Intake { loose, archives, .. } = intake;
    up.sources = archives.iter().filter_map(|(file, rel)| Some((archive_key(rel), std::fs::metadata(file).ok()?.len()))).collect();
    if !archives.is_empty() {
        let (work, pack, projects) = (staging.to_path_buf(), up.name.clone(), !up.projects_of.is_empty());
        let root = tokio::task::spawn_blocking(move || {
            let first: Vec<_> = archives.iter().filter(|a| !unpack::is_following_volume(&a.0)).collect();
            let alone = first.len() == 1 && loose == 0;
            let mut unpacker = Unpacker { budget: limit.saturating_mul(4), entries: 0, work: &work, projects };
            let mut root = None;
            for (source, rel) in first {
                root = unpacker.import(source, rel, &pack, alone, &work.join("files"))?.or(root);
            }
            anyhow::Ok(root)
        })
        .await?
        .map_err(|e| bad(format!("Archive refusée : {e}")))?;
        if let Some(root) = root.filter(|_| auto_name) {
            up.name = folder_name(&root);
        }
    }
    Ok(up)
}

#[derive(serde::Serialize)]
struct Published {
    id: i64,
    name: String,
    /// Fichiers ajoutés.
    count: usize,
    /// Fichiers déjà présents, donc ignorés.
    skipped: usize,
    existing: bool,
    /// Fichiers différents non ajoutés, le pack du même nom ne pouvant pas les recevoir.
    left: usize,
    /// Fichiers du pack relus sur le disque après rangement, et ceux qui manquent.
    checked: usize,
    missing: usize,
    /// Packs tirés de l'envoi ; `id` désigne le premier.
    packs: usize,
    /// Fichiers annexes ajoutés, gardés dans le pack sans être listés.
    extras: usize,
}

/// Fichier gardé avec le pack sans y être listé, images mises à part.
fn is_extra(rel: &str) -> bool {
    let path = FsPath::new(rel);
    formats::kept(path) && !scan::is_indexed(path) && !covers::is_image(path)
}

/// Fichiers reçus, en chemins relatifs à `/`.
fn staged_files(dir: &FsPath) -> Vec<(String, u64)> {
    walkdir::WalkDir::new(dir)
        .sort_by_file_name()
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let rel = e.path().strip_prefix(dir).ok()?.to_string_lossy().replace('\\', "/");
            Some((rel, e.metadata().ok()?.len()))
        })
        .collect()
}

/// Ajoute à un pack importé les fichiers restés en attente ; renvoie le nombre de nouveautés indexées.
fn complete(app: &Shared, user: &User, up: &Upload, pack: &dedup::Pack, pairs: &[(&str, &str)], staged: &FsPath) -> Res<(usize, usize)> {
    let (root, prefix, dest) = if pack.uploaded {
        ("up", pack.id.to_string(), storage::pack_dir(app, pack.id))
    } else {
        ("lib", pack.folder.clone(), app.library_dir().join(&pack.folder))
    };
    let images: Vec<(String, u64)> = staged_files(&dest).into_iter().filter(|f| covers::is_image(FsPath::new(&f.0))).collect();
    let mut moves = Vec::new();
    for (rel, size) in staged_files(staged) {
        let source = staged.join(&rel);
        // Les images suivent aussi : un pack peut recevoir sa couverture après coup.
        if covers::is_image(&source) && images.iter().any(|(r, s)| *s == size && dedup::same_content(&source, &dest.join(r))) {
            continue;
        }
        let placed = dedup::place(&rel, &up.name, pack, pairs);
        if is_extra(&rel) && clean_path(&placed).is_some_and(|p| dedup::same_content(&source, &dest.join(p))) {
            continue;
        }
        moves.push((source, placed));
    }
    // Une analyse en cours effacerait les entrées ajoutées après son parcours.
    let _scan = app.scan.library.lock().unwrap();
    let mut c = app.db.lock().unwrap();
    let tx = c.transaction()?;
    let (mut count, mut extras) = (0, 0);
    for (source, rel) in moves {
        let target = unique(dest.join(clean_path(&rel).ok_or_else(|| bad("Chemin refusé"))?));
        std::fs::create_dir_all(target.parent().unwrap())?;
        storage::move_path(&source, &target)?;
        if !scan::is_indexed(&target) {
            extras += usize::from(!covers::is_image(&target));
            continue;
        }
        let inside = target.strip_prefix(&dest).map_err(|_| bad("Chemin refusé"))?;
        let inside = inside.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
        let rel = format!("{prefix}/{inside}");
        let found = std::fs::metadata(&target)?;
        // La date du disque évite à l'analyse suivante de relire le fichier.
        let mtime = found.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or_else(now, |d| d.as_secs() as i64);
        scan::upsert(&tx, pack.id, root, &Found { rel: rel.clone(), size: found.len() as i64, mtime })?;
        tx.execute("UPDATE samples SET added_by=?1 WHERE root=?2 AND rel_path=?3", params![user.id, root, rel])?;
        if !up.projects_of.is_empty() {
            projects::give(&tx, user.id, &up.projects_of, root, &rel, &target)?;
        }
        count += 1;
    }
    tx.execute("UPDATE packs SET cover=?1 WHERE id=?2", params![covers::find(&dest), pack.id])?;
    tx.commit()?;
    Ok((count, extras))
}

fn create(app: &Shared, user: &User, up: &Upload, staged: &FsPath) -> Res<(i64, usize, usize)> {
    if list_files(staged, "x").is_empty() {
        return Err(bad("Aucun fichier reconnu"));
    }
    let library = app.library_dir();
    let mut c = app.db.lock().unwrap();
    let tx = c.transaction()?;
    tx.execute(
        "INSERT INTO packs(source,name,description,genre,owner_id,visibility,created_at,vendor) VALUES('up',?1,?2,?3,?4,?5,?6,?7)",
        params![up.name, up.description, up.genre, user.id, up.visibility, now(), up.vendor],
    )?;
    let id = tx.last_insert_rowid();
    let dest = storage::new_dir(&library, &up.name, id);
    storage::move_path(staged, &dest)?;
    tx.execute("UPDATE packs SET dir=?1 WHERE id=?2", params![dest.to_string_lossy(), id])?;
    let files = list_files(&dest, &id.to_string());
    for f in &files {
        scan::upsert(&tx, id, "up", f)?;
        if !up.projects_of.is_empty() {
            let inside = f.rel.split_once('/').map_or(f.rel.as_str(), |x| x.1);
            projects::give(&tx, user.id, &up.projects_of, "up", &f.rel, &dest.join(inside))?;
        }
    }
    tx.execute("UPDATE packs SET cover=?1 WHERE id=?2", params![covers::find(&dest), id])?;
    tx.commit()?;
    Ok((id, files.len(), staged_files(&dest).iter().filter(|f| is_extra(&f.0)).count()))
}

/// Place restante pour les imports de ce compte, en octets ; rien : sans limite.
fn quota_left(app: &Shared, user: &User) -> Res<Option<u64>> {
    if user.is_admin {
        return Ok(None);
    }
    let default = app.policy().quota_mb;
    let c = app.db.lock().unwrap();
    let own: i64 = c.query_row("SELECT quota_mb FROM users WHERE id=?1", [user.id], |r| r.get(0))?;
    let mb = match own {
        0 => default,
        n if n < 0 => 0,
        n => n as u64,
    };
    if mb == 0 {
        return Ok(None);
    }
    let used: i64 = c.query_row(
        "SELECT IFNULL(SUM(s.size),0) FROM samples s JOIN packs p ON p.id=s.pack_id
         WHERE (s.root='up' AND IFNULL(s.added_by,p.owner_id)=?1) OR (s.root='lib' AND s.added_by=?1)",
        [user.id],
        |r| r.get(0),
    )?;
    Ok(Some(mb.saturating_mul(1 << 20).saturating_sub(used as u64)))
}

fn within_quota(app: &Shared, user: &User, staged: &FsPath) -> Res<()> {
    if let Some(left) = quota_left(app, user)? {
        let adding: u64 = staged_files(staged).iter().map(|f| f.1).sum();
        if adding > left {
            let message = format!("Quota dépassé : il te reste {} Mo", left >> 20);
            return Err(AppError(StatusCode::PAYLOAD_TOO_LARGE, message));
        }
    }
    Ok(())
}

/// Un genre tiré du dossier de compilation complète un pack qui n'en a pas.
fn give_genre(app: &Shared, user: &User, pack: i64, owner: Option<i64>, genre: &str) -> Res<()> {
    if genre.is_empty() || !user.may_edit(owner) {
        return Ok(());
    }
    let c = app.db.lock().unwrap();
    if c.execute("UPDATE packs SET genre=?2 WHERE id=?1 AND genre=''", params![pack, genre])? > 0 {
        db::fill_genres(&c, Some(pack))?;
    }
    Ok(())
}

/// Publie l'envoi : nouveau pack, ou seulement ce qui manque à un pack déjà présent.
fn publish(app: &Shared, user: &User, up: &Upload, staged: &FsPath) -> Res<Published> {
    let blocked: Vec<String> = {
        let p = app.policy();
        staged_files(staged)
            .into_iter()
            .filter(|f| FsPath::new(&f.0).extension().is_some_and(|x| p.blocks(&x.to_string_lossy())))
            .map(|f| f.0)
            .collect()
    };
    for rel in &blocked {
        std::fs::remove_file(staged.join(rel))?;
    }
    let all = staged_files(staged);
    if all.is_empty() {
        return Err(bad("Aucun fichier reconnu"));
    }
    let incoming: Vec<(String, u64)> = all.into_iter().filter(|f| scan::is_indexed(FsPath::new(&f.0))).collect();
    scan::adopt(app, &up.name)?;
    let packs = dedup::load(&app.db.lock().unwrap(), user)?;
    let found = dedup::find(&packs, user.id, &up.name, &incoming, up.target);
    let matched = dedup::pair(&incoming, &found, |i, e| {
        dedup::same_content(&staged.join(&incoming[i].0), &storage::file_path(app, &e.root, &e.rel))
    });
    let skipped = matched.iter().flatten().count();
    // Un projet déjà présent revient lui aussi à la personne choisie.
    if !up.projects_of.is_empty() {
        for (_, e) in matched.iter().flatten() {
            let file = storage::file_path(app, &e.root, &e.rel);
            projects::give(&app.db.lock().unwrap(), user.id, &up.projects_of, &e.root, &e.rel, &file)?;
        }
    }
    let done = |pack: &dedup::Pack, count, left, extras| {
        Ok(Published { id: pack.id, name: pack.name.clone(), count, skipped, existing: true, left, checked: 0, missing: 0, packs: 1, extras })
    };
    let private = up.visibility == "private";
    let others = app.policy().merge_others;
    let linked = |id| up.target == Some(id) || matched.iter().flatten().any(|m| m.0 == id);
    if let Some(pack) = dedup::target(&found, user.id, &up.name, private, others, linked) {
        for ((rel, _), _) in incoming.iter().zip(&matched).filter(|x| x.1.is_some()) {
            std::fs::remove_file(staged.join(rel))?;
        }
        within_quota(app, user, staged)?;
        give_genre(app, user, pack.id, pack.owner, &up.genre)?;
        let pairs: Vec<(&str, &str)> = incoming
            .iter()
            .zip(&matched)
            .filter_map(|(f, m)| m.filter(|m| m.0 == pack.id).map(|m| (f.0.as_str(), m.1.inner.as_str())))
            .collect();
        let (count, extras) = complete(app, user, up, pack, &pairs, staged)?;
        return done(pack, count, 0, extras);
    }
    if let Some(pack) = found.first().filter(|_| skipped == incoming.len()) {
        give_genre(app, user, pack.id, pack.owner, &up.genre)?;
        return done(pack, 0, 0, 0);
    }
    // Jamais de copie « (2) » d'un pack du même nom sans qu'on l'ait demandé.
    if let Some(pack) = found.iter().find(|p| p.named(&up.name)).filter(|_| !up.force) {
        return done(pack, 0, incoming.len() - skipped, 0);
    }
    within_quota(app, user, staged)?;
    let (id, count, extras) = create(app, user, up, staged)?;
    Ok(Published { id, name: up.name.clone(), count, skipped, existing: false, left: 0, checked: 0, missing: 0, packs: 1, extras })
}

/// Dernière comparaison : chaque fichier annoncé par le pack est bien sur le disque.
fn verify(app: &Shared, pack: i64) -> Res<(usize, usize)> {
    let files: Vec<(String, String)> = app
        .db
        .lock()
        .unwrap()
        .prepare("SELECT root,rel_path FROM samples WHERE pack_id=?1")?
        .query_map([pack], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let missing = files.iter().filter(|f| !storage::file_path(app, &f.0, &f.1).is_file()).count();
    Ok((files.len(), missing))
}

fn archive_key(path: &FsPath) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub async fn upload(State(app): State<Shared>, user: User, origin: Origin, mut multipart: Multipart) -> Res<Json<serde_json::Value>> {
    user.need("upload")?;
    let author = (user.id, user.username.clone());
    let staging = storage::staging(&app)?;
    tokio::fs::create_dir_all(staging.join("files")).await?;
    let mut stream = None;
    let received = receive(&app, user.id, &mut multipart, &staging).await.and_then(|up| allowed(&app, &user, up));
    let result = match received {
        Ok(mut up) => {
            stream = up.stream.take();
            let (app, work) = (app.clone(), staging.clone());
            tokio::task::spawn_blocking(move || publish_all(&app, &user, &up, &work))
                .await
                .map_err(AppError::from)
                .and_then(|r| r)
        }
        Err(e) => Err(e),
    };
    let _ = tokio::fs::remove_dir_all(&staging).await;
    let published = result?;
    // Gardé après un échec : « Réessayer » ne renvoie alors rien.
    if let Some(stream) = stream {
        let _ = tokio::fs::remove_file(stream).await;
    }
    let detail = format!("{} : {} fichier(s)", published.name, published.count);
    audit(&app, Some((author.0, &author.1)), "upload", &detail, &origin.address());
    scan::request(&app, false);
    Ok(Json(serde_json::json!(published)))
}

#[derive(Deserialize)]
pub struct Probe {
    name: String,
    #[serde(default)]
    visibility: String,
    #[serde(default)]
    group: String,
    files: Vec<(String, u64)>,
    #[serde(default)]
    hashes: Vec<Option<String>>,
}

/// Le chemin et la taille repèrent les candidats. Seule une empreinte complète peut prouver
/// qu'un sample est déjà présent ; l'envoi est ensuite recomparé octet par octet.
pub async fn check(State(app): State<Shared>, user: User, Json(probe): Json<Probe>) -> Res<Json<serde_json::Value>> {
    user.need("upload")?;
    if probe.files.len() > MAX_ENTRIES {
        return Err(bad("Trop de fichiers"));
    }
    tokio::task::spawn_blocking(move || compare(&app, &user, probe)).await?.map(Json)
}

fn compare(app: &Shared, user: &User, probe: Probe) -> Res<serde_json::Value> {
    let name = probe.name.trim();
    let files: Vec<(usize, String, u64)> = probe
        .files
        .iter()
        .enumerate()
        .filter_map(|(i, (path, size))| {
            let path = clean_path(path).filter(|p| formats::kept(p))?;
            if path.extension().is_some_and(|x| app.policy().blocks(&x.to_string_lossy())) {
                return None;
            }
            Some((i, path.to_string_lossy().replace('\\', "/"), *size))
        })
        .collect();
    let indexed: Vec<&(usize, String, u64)> = files.iter().filter(|f| scan::is_indexed(FsPath::new(&f.1))).collect();
    let incoming: Vec<(String, u64)> = indexed.iter().map(|f| (f.1.clone(), f.2)).collect();
    if scan::adopt(app, name)? {
        scan::request(app, false);
    }
    let packs = dedup::load(&app.db.lock().unwrap(), user)?;
    let found = dedup::find(&packs, user.id, name, &incoming, None);
    let limit = max_upload(app);
    let present = |pack: &dedup::Pack, missing: usize| -> Res<serde_json::Value> {
        give_genre(app, user, pack.id, pack.owner, meta::named_genre(&probe.group).unwrap_or_default())?;
        Ok(serde_json::json!({ "status": "present", "pack": { "id": pack.id, "name": pack.name }, "missing": missing, "limit": limit }))
    };
    let mut existing_hashes: HashMap<(String, String), Option<String>> = HashMap::new();
    let matched = dedup::pair(&incoming, &found, |i, e| {
        let Some(expected) = probe.hashes.get(indexed[i].0).and_then(Option::as_deref)
            .filter(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())) else { return false };
        existing_hashes.entry((e.root.clone(), e.rel.clone())).or_insert_with(|| {
            let mut file = File::open(storage::file_path(app, &e.root, &e.rel)).ok()?;
            let mut digest = Sha256::new();
            let mut buffer = [0; 65536];
            loop {
                let n = file.read(&mut buffer).ok()?;
                if n == 0 { break; }
                digest.update(&buffer[..n]);
            }
            Some(format!("{:x}", digest.finalize()))
        }).as_deref().is_some_and(|actual| actual.eq_ignore_ascii_case(expected))
    });
    let verify: Vec<usize> = files.iter().filter(|f| {
        scan::is_indexed(FsPath::new(&f.1))
            && probe.hashes.get(f.0).and_then(Option::as_deref).is_none()
            && found.iter().any(|p| p.files.iter().any(|e| e.size == f.2))
    }).map(|f| f.0).collect();
    let private = probe.visibility == "private" || !user.can("share");
    let linked = |id| matched.iter().flatten().any(|m| m.0 == id);
    let partial = |pack: &dedup::Pack, only_extras: bool| {
        let known: HashSet<usize> = indexed.iter().zip(&matched).filter(|x| x.1.is_some()).map(|x| x.0 .0).collect();
        let pairs: Vec<(&str, &str)> = incoming
            .iter()
            .zip(&matched)
            .filter_map(|(f, m)| m.filter(|m| m.0 == pack.id).map(|m| (f.0.as_str(), m.1.inner.as_str())))
            .collect();
        let (send, paths): (Vec<usize>, Vec<String>) = files
            .iter()
            .filter(|f| !known.contains(&f.0) && (!only_extras || is_extra(&f.1)))
            // Suivre le rangement du pack présent, repéré grâce aux fichiers reconnus.
            .map(|f| (f.0, if pairs.is_empty() || unpack::is_archive(FsPath::new(&f.1)) { f.1.clone() } else { dedup::place(&f.1, name, pack, &pairs) }))
            .unzip();
        serde_json::json!({ "status": "partial", "pack": { "id": pack.id, "name": pack.name }, "send": send, "paths": paths, "present": known.len(), "verify": verify, "limit": limit })
    };
    if let Some((id, _)) = matched.first().copied().flatten().filter(|(id, _)| matched.iter().all(|m| m.is_some_and(|(other, _)| other == *id))) {
        if let Some(pack) = packs.iter().find(|p| p.id == id) {
            if dedup::target(&found, user.id, name, private, app.policy().merge_others, &linked).is_some_and(|t| t.id == id) {
                if files.iter().any(|f| is_extra(&f.1)) {
                    return Ok(partial(pack, true));
                }
            }
            return present(pack, 0);
        }
    }
    let Some(pack) = dedup::target(&found, user.id, name, private, app.policy().merge_others, linked) else {
        return Ok(serde_json::json!({ "status": "new", "pack": null, "limit": limit, "doubt": doubt(app, user, &packs, name, private) }));
    };
    Ok(partial(pack, false))
}

/// Ce qui laisse penser qu'un nouveau pack serait mal rangé ; l'import attend alors une réponse.
fn doubt(app: &Shared, user: &User, packs: &[dedup::Pack], name: &str, private: bool) -> Option<serde_json::Value> {
    if let Some(near) = dedup::near(packs, name) {
        let others = app.policy().merge_others;
        let into = dedup::target(&[near], user.id, &near.name, private, others, |_| true)
            .map(|p| serde_json::json!({ "id": p.id, "name": p.name }));
        return Some(serde_json::json!({ "reason": format!("Un pack proche existe déjà : « {} »", near.name), "pack": into }));
    }
    dedup::vague(name).then(|| serde_json::json!({ "reason": format!("« {name} » ressemble à une rubrique, pas à un nom de pack"), "pack": null }))
}

#[derive(Deserialize)]
pub struct Tree {
    /// Dossier choisi, quand les chemins en partent.
    #[serde(default)]
    root: String,
    /// Un son par dossier qui en tient, et toutes les archives.
    files: Vec<String>,
}

/// Les dossiers qui ne font que rassembler des packs (`sure` : sans doute possible) ou dont le nom
/// donne un genre (`genre`).
pub async fn groups(user: User, Json(probe): Json<Tree>) -> Res<Json<Vec<serde_json::Value>>> {
    user.need("upload")?;
    if probe.files.len() > MAX_ENTRIES {
        return Err(bad("Trop de fichiers"));
    }
    let boxes: HashMap<String, bool> = layout::boxes(probe.files.iter().map(String::as_str)).into_iter().collect();
    let mut folders: BTreeSet<&str> = probe.files.iter().flat_map(|f| f.match_indices('/').map(|(i, _)| &f[..i])).collect();
    folders.insert("");
    let found = folders.into_iter().filter_map(|path| {
        let name = if path.is_empty() { probe.root.as_str() } else { path.rsplit('/').next().unwrap_or(path) };
        let (sure, genre) = (boxes.get(path), meta::is_group_name(name));
        (sure.is_some() || genre).then(|| serde_json::json!({ "path": path, "split": sure.is_some(), "sure": sure == Some(&true), "genre": genre }))
    });
    Ok(Json(found.collect()))
}

struct Target {
    owner: Option<i64>,
    source: String,
    name: String,
    visibility: String,
}

/// Un pack que ce compte voit.
fn seen(app: &Shared, user: &User, id: i64) -> Res<Target> {
    let found = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT owner_id,source,name,visibility FROM packs WHERE id=?1", [id], |r| {
            Ok(Target { owner: r.get(0)?, source: r.get(1)?, name: r.get(2)?, visibility: r.get(3)? })
        })
        .optional()?
        .ok_or_else(not_found)?;
    if user.is_admin || found.visibility == "shared" || found.owner == Some(user.id) {
        Ok(found)
    } else {
        Err(forbidden())
    }
}

#[derive(Deserialize)]
pub struct Edit {
    name: Option<String>,
    description: Option<String>,
    genre: Option<String>,
    vendor: Option<String>,
    visibility: Option<String>,
}

pub async fn edit(
    State(app): State<Shared>,
    user: User,
    origin: Origin,
    Path(id): Path<i64>,
    Json(e): Json<Edit>,
) -> Res<Json<()>> {
    let pack = seen(&app, &user, id)?;
    if !user.may_edit(pack.owner) {
        return Err(forbidden());
    }
    let source = pack.source;
    // La visibilité appartient au propriétaire ; partager demande en plus la permission.
    let visibility = e.visibility.filter(|v| (v == "shared" || v == "private") && *v != pack.visibility);
    if visibility.is_some() && !(user.is_admin || pack.owner == Some(user.id)) {
        return Err(forbidden());
    }
    if visibility.as_deref() == Some("shared") {
        user.need("share")?;
    }
    audit(&app, Some((user.id, &user.username)), "pack_edit", &pack.name, &origin.address());
    let c = app.db.lock().unwrap();
    // Le nom d'un pack de bibliothèque est celui de son dossier.
    if let Some(v) = e.name.filter(|v| source == "up" && !v.trim().is_empty()) {
        c.execute("UPDATE packs SET name=?2 WHERE id=?1", params![id, v.trim()])?;
        db::fill_genres(&c, Some(id))?;
    }
    if let Some(v) = e.description {
        c.execute("UPDATE packs SET description=?2 WHERE id=?1", params![id, v])?;
    }
    if let Some(v) = e.genre {
        c.execute("UPDATE packs SET genre=?2 WHERE id=?1", params![id, v])?;
        db::fill_genres(&c, Some(id))?;
    }
    if let Some(v) = e.vendor {
        c.execute("UPDATE packs SET vendor=?2 WHERE id=?1", params![id, v.trim().chars().take(60).collect::<String>()])?;
    }
    if let Some(v) = visibility {
        c.execute("UPDATE packs SET visibility=?2 WHERE id=?1", params![id, v])?;
    }
    Ok(Json(()))
}

pub async fn delete(State(app): State<Shared>, user: User, origin: Origin, Path(id): Path<i64>) -> Res<Json<()>> {
    let pack = seen(&app, &user, id)?;
    if !user.may_delete(pack.owner) {
        return Err(forbidden());
    }
    if pack.source != "up" {
        return Err(bad("Un pack du dossier principal se supprime depuis le dossier"));
    }
    let dir = storage::pack_dir(&app, id);
    app.db.lock().unwrap().execute("DELETE FROM packs WHERE id=?1", [id])?;
    audit(&app, Some((user.id, &user.username)), "pack_delete", &pack.name, &origin.address());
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
pub async fn send_zip(app: &Shared, user: &User, name: &str, clause: &str, value: i64, whole: Option<PathBuf>, req: Request) -> Res<Response> {
    user.need("download")?;
    let (allowed, max) = {
        let p = app.policy();
        (p.zip_downloads || user.is_admin, if user.is_admin { 0 } else { p.max_zip_mb })
    };
    if !allowed {
        return Err(AppError(StatusCode::FORBIDDEN, "Les exports ZIP sont désactivés".into()));
    }
    let mut sql = Sql::visible(user);
    sql.clauses.push(clause.to_string());
    sql.params.push(Value::from(value));
    let rows: Vec<(String, String, String, i64)> = {
        let c = app.db.lock().unwrap();
        let mut st = c.prepare(&format!(
            "SELECT s.root,s.rel_path,p.name,s.size FROM samples s JOIN packs p ON p.id=s.pack_id WHERE {}",
            sql.where_sql()
        ))?;
        let rows = st.query_map(params_from_iter(sql.params), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    // Un pack entier part avec ses notes, échantillons Kontakt et autres fichiers non listés.
    let beside: Vec<(String, u64)> = whole.as_deref().filter(|_| !rows.is_empty()).map_or_else(Vec::new, |dir| {
        let policy = app.policy();
        staged_files(dir)
            .into_iter()
            .filter(|f| {
                let path = FsPath::new(&f.0);
                formats::kept(path) && !scan::is_indexed(path) && !path.extension().is_some_and(|x| policy.blocks(&x.to_string_lossy()))
            })
            .collect()
    });
    let total = rows.iter().map(|r| r.3 as u64).chain(beside.iter().map(|f| f.1)).sum::<u64>();
    if max > 0 && total > max.saturating_mul(1 << 20) {
        return Err(AppError(StatusCode::PAYLOAD_TOO_LARGE, format!("Export ZIP limité à {max} Mo")));
    }
    // file_path() verrouille la base : à appeler après avoir relâché la connexion.
    let top = rows.first().map(|r| clean_component(&r.2).unwrap_or_else(|| "pack".into())).unwrap_or_default();
    let mut files: Vec<(PathBuf, String)> = rows
        .into_iter()
        .map(|(root, rel, pack, _)| {
            let inner = rel.split_once('/').map(|x| x.1).unwrap_or(&rel);
            let pack = clean_component(&pack).unwrap_or_else(|| "pack".into());
            (storage::file_path(app, &root, &rel), format!("{pack}/{inner}"))
        })
        .collect();
    if files.is_empty() {
        return Err(not_found());
    }
    if let Some(dir) = whole {
        files.extend(beside.into_iter().map(|(rel, _)| (dir.join(&rel), format!("{top}/{rel}"))));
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
    note_download(app, user, &file_name);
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
    let folder = if source == "lib" { app.library_dir().join(name) } else { storage::pack_dir(&app, id) };
    let mut r = serve(folder.join(cover), req).await?;
    r.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    Ok(r)
}

pub async fn zip_pack(State(app): State<Shared>, user: User, Path(id): Path<i64>, req: Request) -> Res<Response> {
    let (name, source): (String, String) = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT name,source FROM packs WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(not_found)?;
    // Les sons posés à la racine du dossier principal n'ont pas de dossier à eux.
    let folder = if source == "up" { storage::pack_dir(&app, id) } else { app.library_dir().join(&name) };
    let own = !name.is_empty() && folder.is_dir();
    send_zip(&app, &user, &name, "p.id=?", id, own.then_some(folder), req).await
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

    fn wav(level: i16) -> Vec<u8> {
        let spec = hound::WavSpec { channels: 1, sample_rate: 44_100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut out = std::io::Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(&mut out, spec).unwrap();
        for i in 0..4410 {
            writer.write_sample(if i % 100 < 50 { level } else { -level }).unwrap();
        }
        writer.finalize().unwrap();
        out.into_inner()
    }

    async fn call(app: &Shared, cookie: &str, method: &str, uri: &str, kind: &str, body: Vec<u8>) -> (header::HeaderMap, Vec<u8>) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, kind)
            .body(axum::body::Body::from(body))
            .unwrap();
        let response = tower::ServiceExt::oneshot(crate::router(app.clone()), request).await.unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec();
        assert!(status.is_success(), "{method} {uri} : {status} {}", String::from_utf8_lossy(&body));
        (headers, body)
    }

    async fn json(app: &Shared, cookie: &str, method: &str, uri: &str, body: serde_json::Value) -> serde_json::Value {
        let body = if body.is_null() { Vec::new() } else { body.to_string().into_bytes() };
        serde_json::from_slice(&call(app, cookie, method, uri, "application/json", body).await.1).unwrap()
    }

    /// Suit checkJob puis uploadJob : le précontrôle repère les candidats, leurs empreintes
    /// déterminent le plan, et seul partial.send part au serveur. Aucun force implicite.
    async fn web_import_files(app: &Shared, cookie: &str, files: &[(&str, &[u8])], force: bool) -> (serde_json::Value, serde_json::Value) {
        let paths: Vec<_> = files.iter().map(|(path, data)| serde_json::json!([path, data.len()])).collect();
        let probe = serde_json::json!({ "name": "Kit", "visibility": "shared", "files": paths });
        let mut checked = json(app, cookie, "POST", "/api/packs/check", probe.clone()).await;
        if let Some(verify) = checked["verify"].as_array().filter(|v| !v.is_empty()) {
            let mut hashes = vec![None; files.len()];
            for index in verify.iter().filter_map(|i| i.as_u64()) {
                let index = index as usize;
                hashes[index] = Some(format!("{:x}", Sha256::digest(files[index].1)));
            }
            let mut probe = probe;
            probe["hashes"] = serde_json::json!(hashes);
            checked = json(app, cookie, "POST", "/api/packs/check", probe).await;
        }
        if checked["status"] == "present" && !force {
            return (checked.clone(), serde_json::json!({ "id": checked["pack"]["id"], "count": 0, "skipped": 0, "present": true }));
        }
        let asked: Vec<usize> = if checked["status"] == "partial" && !force {
            checked["send"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect()
        } else {
            (0..files.len()).collect()
        };
        let mut fields = vec![("name", "Kit".to_string()), ("visibility", "shared".to_string())];
        if force {
            fields.push(("force", "1".to_string()));
        } else if checked["status"] == "partial" {
            fields.push(("target", checked["pack"]["id"].as_i64().unwrap().to_string()));
        }
        let mut body = Vec::new();
        for (name, value) in fields {
            write!(body, "--LS\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").unwrap();
        }
        for (position, index) in asked.into_iter().enumerate() {
            let (path, data) = files[index];
            let path = if checked["status"] == "partial" && !force { checked["paths"][position].as_str().unwrap() } else { path };
            write!(body, "--LS\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{path}\"\r\n\r\n").unwrap();
            body.extend_from_slice(data);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(b"--LS--\r\n");
        let published = call(app, cookie, "POST", "/api/packs", "multipart/form-data; boundary=LS", body).await.1;
        (checked, serde_json::from_slice(&published).unwrap())
    }

    async fn web_import(app: &Shared, cookie: &str, path: &str, data: &[u8]) -> (serde_json::Value, serde_json::Value) {
        web_import_files(app, cookie, &[(path, data)], false).await
    }

    /// Les fichiers du pack tels qu'on les télécharge, dans l'ordre de leur import.
    async fn contents(app: &Shared, cookie: &str, pack: i64) -> Vec<Vec<u8>> {
        let found = json(app, cookie, "GET", &format!("/api/samples?pack={pack}"), serde_json::Value::Null).await;
        let mut ids: Vec<i64> = found["items"].as_array().unwrap().iter().map(|s| s["id"].as_i64().unwrap()).collect();
        ids.sort_unstable();
        let mut out = Vec::new();
        for id in ids {
            out.push(call(app, cookie, "GET", &format!("/api/samples/{id}/download"), "", Vec::new()).await.1);
        }
        out
    }

    async fn test_app() -> (PathBuf, Shared, String) {
        let dir = std::env::temp_dir().join(format!("legabrowser-import-{}", random_token()));
        for sub in ["data/uploads", "data/tmp", "data/preview", "library"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        let cfg = crate::Config {
            library_dir: dir.join("library"),
            data_dir: dir.join("data"),
            allow_registration: true,
            secure_cookie: false,
            max_upload: 1 << 20,
            ignore_ip_rules: false,
        };
        let db = db::open(&cfg.data_dir.join("legasplice.db")).unwrap();
        let app: Shared = std::sync::Arc::new(crate::App::new(cfg, db));
        let account = serde_json::json!({ "username": "tester", "password": random_token() });
        let (headers, _) = call(&app, "", "POST", "/api/auth/register", "application/json", account.to_string().into_bytes()).await;
        let cookie = headers[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_string();

        (dir, app, cookie)
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[tokio::test]
    async fn projects_sent_for_someone_stay_zipped_and_are_theirs() {
        let (dir, app, cookie) = test_app().await;
        let account = serde_json::json!({ "username": "Nova", "password": random_token() });
        call(&app, "", "POST", "/api/auth/register", "application/json", account.to_string().into_bytes()).await;
        let archive = zip_of(&[("Rendu/mix.wav", &wav(900)), ("Source/FL/Song.flp", b"FLhd")]);
        let mut body = Vec::new();
        for (name, value) in [("name", "Song"), ("visibility", "shared"), ("projects_of", "nova")] {
            write!(body, "--LS\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").unwrap();
        }
        write!(body, "--LS\r\nContent-Disposition: form-data; name=\"files\"; filename=\"Song.zip\"\r\n\r\n").unwrap();
        body.extend_from_slice(&archive);
        body.extend_from_slice(b"\r\n--LS--\r\n");
        let sent = call(&app, &cookie, "POST", "/api/packs", "multipart/form-data; boundary=LS", body).await.1;
        let sent: serde_json::Value = serde_json::from_slice(&sent).unwrap();
        assert_eq!((sent["count"].as_u64(), sent["missing"].as_u64()), (Some(1), Some(0)));
        scanned(&app).await;
        let found = json(&app, &cookie, "GET", "/api/projects", serde_json::Value::Null).await;
        let project = &found["items"][0];
        assert_eq!((project["artist"].as_str(), project["artist_src"].as_str()), (Some("Nova"), Some("manual")));
        assert_eq!(contents(&app, &cookie, sent["id"].as_i64().unwrap()).await, [archive]);
        finish_test(dir, app).await;
    }

    #[tokio::test]
    async fn only_other_software_projects_are_deleted() {
        let (dir, app, cookie) = test_app().await;
        let library = dir.join("library");
        let files: [(&str, Vec<u8>); 6] = [
            ("Mix/Set Project/Set.als", b"a".to_vec()),
            ("Mix/Morceau.rpp", b"r".to_vec()),
            ("Mix/Autre.zip", zip_of(&[("Autre/Autre.cpr", b"c"), ("Autre/a.wav", b"w")])),
            ("Mix/Song.flp", b"FLhd".to_vec()),
            ("Mix/Beat.zip", zip_of(&[("Beat.flp", b"FLhd")])),
            ("Mix/Banque.zip", zip_of(&[("Banque/Kicks/k.wav", b"k")])),
        ];
        for (rel, data) in &files {
            std::fs::create_dir_all(library.join(rel).parent().unwrap()).unwrap();
            std::fs::write(library.join(rel), data).unwrap();
        }
        std::fs::create_dir_all(library.join("Seul")).unwrap();
        std::fs::write(library.join("Seul/x.als"), b"x").unwrap();
        scanned(&app).await;
        let found = json(&app, &cookie, "GET", "/api/admin/foreign-projects", serde_json::Value::Null).await;
        let rows = found.as_array().unwrap();
        let mut paths: Vec<&str> = rows.iter().map(|r| r["path"].as_str().unwrap()).collect();
        paths.sort_unstable();
        assert_eq!(paths, ["Mix/Autre.zip", "Mix/Morceau.rpp", "Mix/Set Project/Set.als", "Seul/x.als"]);
        // Un identifiant qui ne figure pas dans la liste n'efface rien.
        let songs = json(&app, &cookie, "GET", "/api/samples?family=project", serde_json::Value::Null).await;
        let mut ids: Vec<i64> = songs["items"].as_array().unwrap().iter().map(|s| s["id"].as_i64().unwrap()).collect();
        ids.extend(rows.iter().map(|r| r["id"].as_i64().unwrap()));
        let done = json(&app, &cookie, "POST", "/api/admin/foreign-projects", serde_json::json!({ "ids": ids })).await;
        assert_eq!((done["removed"].as_u64(), done["failed"].as_array().map(Vec::len)), (Some(4), Some(0)));
        for kept in ["Mix/Song.flp", "Mix/Beat.zip", "Mix/Banque.zip"] {
            assert!(library.join(kept).is_file(), "{kept}");
        }
        for gone in ["Mix/Set Project", "Mix/Morceau.rpp", "Mix/Autre.zip", "Seul"] {
            assert!(!library.join(gone).exists(), "{gone}");
        }
        let packs = json(&app, &cookie, "GET", "/api/packs", serde_json::Value::Null).await;
        assert_eq!(packs.as_array().unwrap().len(), 1);
        finish_test(dir, app).await;
    }

    async fn finish_test(dir: PathBuf, app: Shared) {
        while app.scan.running.load(std::sync::atomic::Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn pack_maker_comes_from_the_name_until_typed() {
        let (dir, app, cookie) = test_app().await;
        let (_, published) = web_import(&app, &cookie, "Kit/kick.wav", &wav(1000)).await;
        let uri = format!("/api/packs/{}", published["id"]);
        for (change, vendor, maker) in [
            (serde_json::json!({ "name": "Cymatics - Eternity" }), "", "Cymatics"),
            (serde_json::json!({ "vendor": " Splice " }), "Splice", "Splice"),
            (serde_json::json!({ "vendor": "", "name": "Kit" }), "", ""),
        ] {
            json(&app, &cookie, "PATCH", &uri, change).await;
            let packs = json(&app, &cookie, "GET", "/api/packs", serde_json::Value::Null).await;
            assert_eq!((packs[0]["vendor"].as_str(), packs[0]["maker"].as_str()), (Some(vendor), Some(maker)));
        }
        finish_test(dir, app).await;
    }

    #[tokio::test]
    async fn web_import_compares_content_before_calling_it_a_duplicate() {
        let (dir, app, cookie) = test_app().await;
        let (first, second) = (wav(1000), wav(2000));
        assert_eq!(first.len(), second.len());
        assert_ne!(first, second);
        let path = "Kit/Kicks/kick.wav";

        let (_, published) = web_import(&app, &cookie, path, &first).await;
        assert_eq!((published["count"].as_u64(), published["skipped"].as_u64()), (Some(1), Some(0)));
        let pack = published["id"].as_i64().unwrap();

        let candidate = json(&app, &cookie, "POST", "/api/packs/check", serde_json::json!({
            "name": "Kit", "visibility": "shared", "files": [[path, second.len()]],
        })).await;
        assert_eq!(candidate["status"], "partial");
        assert_eq!(candidate["verify"], serde_json::json!([0]));

        let (checked, published) = web_import(&app, &cookie, path, &second).await;
        assert_eq!(checked["status"], "partial");
        assert_eq!(checked["send"], serde_json::json!([0]));
        assert_eq!(published["id"].as_i64(), Some(pack));
        assert_eq!((published["count"].as_u64(), published["skipped"].as_u64()), (Some(1), Some(0)));
        assert_eq!(contents(&app, &cookie, pack).await, [first.clone(), second.clone()]);

        let (checked, published) = web_import(&app, &cookie, path, &second).await;
        assert_eq!(checked["status"], "present");
        assert_eq!(published["count"], 0);
        assert_eq!(contents(&app, &cookie, pack).await, [first, second]);

        finish_test(dir, app).await;
    }

    #[tokio::test]
    async fn web_import_force_is_separate_from_standard_import() {
        let (dir, app, cookie) = test_app().await;
        let sample = wav(1000);
        let (_, first) = web_import(&app, &cookie, "Kit/kick.wav", &sample).await;
        let pack = first["id"].as_i64().unwrap();
        let (checked, forced) = web_import_files(&app, &cookie, &[("Kit/kick.wav", &sample)], true).await;
        assert_eq!(checked["status"], "present");
        assert_eq!(forced["id"].as_i64(), Some(pack));
        assert_eq!((forced["count"].as_u64(), forced["skipped"].as_u64()), (Some(0), Some(1)));
        assert_eq!(contents(&app, &cookie, pack).await, [sample]);
        finish_test(dir, app).await;
    }

    #[tokio::test]
    async fn web_import_partial_sends_changed_new_but_not_identical() {
        let (dir, app, cookie) = test_app().await;
        let (old_kick, changed_kick, snare, hat) = (wav(1000), wav(2000), wav(3000), wav(4000));
        assert_eq!(old_kick.len(), changed_kick.len());
        let (_, initial) = web_import_files(&app, &cookie, &[
            ("Kit/Kicks/kick.wav", &old_kick),
            ("Kit/Hats/hat.wav", &hat),
        ], false).await;
        let pack = initial["id"].as_i64().unwrap();
        let (checked, published) = web_import_files(&app, &cookie, &[
            ("Kit/Kicks/kick.wav", &changed_kick),
            ("Kit/Snares/snare.wav", &snare),
            ("Kit/Hats/hat.wav", &hat),
        ], false).await;
        assert_eq!(checked["status"], "partial");
        assert_eq!(checked["send"], serde_json::json!([0, 1]));
        assert_eq!(published["id"].as_i64(), Some(pack));
        assert_eq!((published["count"].as_u64(), published["skipped"].as_u64()), (Some(2), Some(0)));
        let contents = contents(&app, &cookie, pack).await;
        assert_eq!(contents.len(), 4);
        for expected in [&old_kick, &hat, &changed_kick, &snare] {
            assert_eq!(contents.iter().filter(|actual| *actual == expected).count(), 1);
        }
        finish_test(dir, app).await;
    }

    async fn scanned(app: &Shared) {
        crate::scan::request(app, false);
        while app.scan.running.load(std::sync::atomic::Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    #[tokio::test]
    async fn root_folders_kept_elsewhere_are_cleaned() {
        let (dir, app, cookie) = test_app().await;
        let library = dir.join("library");
        let put = |path: &str, data: &[u8]| {
            std::fs::create_dir_all(library.join(path).parent().unwrap()).unwrap();
            std::fs::write(library.join(path), data).unwrap();
        };
        let (a, b, c, d) = (wav(500), wav(600), wav(700), wav(800));
        for (path, data) in [
            ("Neon/a.wav", &a), ("Neon/Drums/b.wav", &b), ("Vrac/Neon/a.wav", &a), ("Vrac/Neon/Drums/b.wav", &b),
            // Un fichier propre au dossier de la racine : il suit, rien n'est perdu.
            ("Dusk/c.wav", &c), ("Dusk/own.wav", &d), ("Vrac/Tri/Dusk/c.wav", &c),
            ("Wave/a.wav", &a), ("Wave (2)/a.wav", &a),
            // Nom trop vague, ou même nom sans aucun fichier commun : pas touchés.
            ("Kicks/a.wav", &a), ("Vrac/Kicks/a.wav", &a), ("Solo/a.wav", &a), ("Vrac/Solo/z.wav", &b),
        ] {
            put(path, data);
        }
        put("Neon/Thumbs.db", b"x");
        let (_, published) = web_import(&app, &cookie, "Kit/k.wav", &wav(900)).await;
        // « Kit » serait un nom trop vague : le pack importé prend un vrai titre.
        let imported = library.join("Orbit");
        std::fs::rename(crate::storage::pack_dir(&app, published["id"].as_i64().unwrap()), &imported).unwrap();
        app.db.lock().unwrap()
            .execute("UPDATE packs SET name='Orbit', dir=?2 WHERE id=?1", rusqlite::params![published["id"].as_i64(), imported.to_str()])
            .unwrap();
        put("Vrac/Orbit/k.wav", &wav(900));
        scanned(&app).await;
        let id = |rel: &str| -> i64 {
            app.db.lock().unwrap().query_row("SELECT id FROM samples WHERE rel_path=?1", [rel], |r| r.get(0)).unwrap()
        };
        let favorite = id("Neon/a.wav");
        app.db.lock().unwrap().execute("INSERT INTO favorites(user_id,sample_id) SELECT id,?1 FROM users", [favorite]).unwrap();
        let found = json(&app, &cookie, "GET", "/api/admin/doubles", serde_json::Value::Null).await;
        let rows: Vec<(&str, &str, u64, u64)> = found.as_array().unwrap().iter()
            .map(|f| (f["name"].as_str().unwrap(), f["into"].as_str().unwrap(), f["same"].as_u64().unwrap(), f["extra"].as_u64().unwrap()))
            .collect();
        assert_eq!(rows, [("Dusk", "Vrac/Tri/Dusk", 1, 1), ("Neon", "Vrac/Neon", 2, 0), ("Orbit", "Vrac/Orbit", 1, 0), ("Wave (2)", "Wave", 1, 0)]);
        let names: Vec<&str> = rows.iter().map(|r| r.0).collect();
        let done = json(&app, &cookie, "POST", "/api/admin/doubles", serde_json::json!({ "names": names })).await;
        assert_eq!((done["removed"].as_u64(), done["erased"].as_u64(), done["moved"].as_u64()), (Some(4), Some(5), Some(1)));
        scanned(&app).await;
        for gone in ["Neon", "Dusk", "Wave (2)"] {
            assert!(!library.join(gone).exists(), "{gone}");
        }
        assert!(!imported.exists());
        for kept in ["Vrac/Neon/a.wav", "Vrac/Tri/Dusk/own.wav", "Wave/a.wav", "Kicks/a.wav", "Solo/a.wav", "Vrac/Orbit/k.wav"] {
            assert!(library.join(kept).is_file(), "{kept}");
        }
        // Lu avant de reprendre la base : `id` la verrouille aussi.
        let moved_to = id("Vrac/Neon/a.wav");
        let followed: i64 = app.db.lock().unwrap()
            .query_row("SELECT COUNT(*) FROM favorites WHERE sample_id=?1", [moved_to], |r| r.get(0))
            .unwrap();
        assert_eq!(followed, 1);
        let packs = json(&app, &cookie, "GET", "/api/packs", serde_json::Value::Null).await;
        let mut named: Vec<&str> = packs.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
        named.sort_unstable();
        assert_eq!(named, ["Kicks", "Solo", "Vrac", "Wave"]);
        let again = json(&app, &cookie, "GET", "/api/admin/doubles", serde_json::Value::Null).await;
        assert_eq!(again.as_array().unwrap().len(), 0);
        finish_test(dir, app).await;
    }

    #[tokio::test]
    async fn search_hides_dead_waves_and_gathers_copies() {
        let (dir, app, cookie) = test_app().await;
        let library = dir.join("library");
        let kick = wav(500);
        for (path, data) in [("A/Kick.wav", &kick[..]), ("B/Kick.wav", &kick[..]), ("A/Broken.wav", b"rien".as_slice()), ("A/Broken.mp3", b"rien".as_slice())] {
            std::fs::create_dir_all(library.join(path).parent().unwrap()).unwrap();
            std::fs::write(library.join(path), data).unwrap();
        }
        web_import(&app, &cookie, "Kit/Gone.wav", &wav(900)).await;
        scanned(&app).await;
        let (root, rel): (String, String) = app.db.lock().unwrap()
            .query_row("SELECT root,rel_path FROM samples WHERE name='Gone'", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(root, "up");
        let gone = crate::storage::file_path(&app, &root, &rel);
        let list = |query: String| {
            let (app, cookie) = (app.clone(), cookie.clone());
            async move {
                let found = json(&app, &cookie, "GET", &format!("/api/samples?sort=name&dir=asc{query}"), serde_json::Value::Null).await;
                let rows: Vec<(String, i64)> = found["items"].as_array().unwrap().iter()
                    .map(|s| (format!("{}.{}", s["name"].as_str().unwrap(), s["ext"].as_str().unwrap()), s["copies"].as_i64().unwrap()))
                    .collect();
                assert_eq!(found["total"].as_u64(), Some(rows.len() as u64));
                rows
            }
        };
        let row = |name: &str, copies: i64| (name.to_string(), copies);
        // Le WAV illisible disparaît, pas les autres formats ; les deux kicks identiques n'en font qu'un.
        assert_eq!(list(String::new()).await, [row("Broken.mp3", 1), row("Gone.wav", 1), row("Kick.wav", 2)]);
        let pack: i64 = app.db.lock().unwrap().query_row("SELECT pack_id FROM samples WHERE rel_path='B/Kick.wav'", [], |r| r.get(0)).unwrap();
        assert_eq!(list(format!("&pack={pack}")).await, [row("Kick.wav", 1)]);
        let kept = std::fs::read(&gone).unwrap();
        std::fs::remove_file(&gone).unwrap();
        scanned(&app).await;
        assert_eq!(list(String::new()).await, [row("Broken.mp3", 1), row("Kick.wav", 2)]);
        std::fs::write(&gone, kept).unwrap();
        scanned(&app).await;
        assert_eq!(list(String::new()).await.len(), 3);
        finish_test(dir, app).await;
    }

    #[tokio::test]
    async fn imports_live_in_the_samples_folder_without_being_indexed_twice() {
        let (dir, app, cookie) = test_app().await;
        let library = dir.join("library");
        std::fs::create_dir_all(library.join("Kit")).unwrap();
        std::fs::write(library.join("Kit/own.wav"), wav(500)).unwrap();
        scanned(&app).await;
        let (first, second) = (wav(1000), wav(2000));
        let (_, published) = web_import_files(&app, &cookie, &[("Kit/kick.wav", &first)], true).await;
        let pack = published["id"].as_i64().unwrap();
        web_import(&app, &cookie, "Kit/snare.wav", &second).await;
        // Sans « Importer quand même », un nom déjà pris ne crée jamais de copie.
        assert!(!library.join("Kit (3)").exists());
        let folder = crate::storage::pack_dir(&app, pack);
        assert_eq!(folder, library.join("Kit (2)"));
        assert_eq!(walkdir::WalkDir::new(&folder).into_iter().filter(|e| e.as_ref().unwrap().file_type().is_file()).count(), 2);
        assert!(std::fs::read_dir(dir.join("data/uploads")).unwrap().next().is_none());
        assert!(std::fs::read_dir(library.join(".envois")).unwrap().next().is_none());
        scanned(&app).await;
        let packs = json(&app, &cookie, "GET", "/api/packs", serde_json::Value::Null).await;
        assert_eq!(packs.as_array().unwrap().len(), 2);
        assert_eq!(contents(&app, &cookie, pack).await, [first, second]);
        json(&app, &cookie, "DELETE", &format!("/api/packs/{pack}"), serde_json::Value::Null).await;
        assert!(!folder.exists() && library.join("Kit/own.wav").is_file());
        finish_test(dir, app).await;
    }

    #[tokio::test]
    async fn a_pack_already_in_the_library_is_completed_instead_of_copied() {
        let (dir, app, cookie) = test_app().await;
        let library = dir.join("library");
        let (old, new) = (wav(500), wav(1000));
        std::fs::create_dir_all(library.join("Kit")).unwrap();
        std::fs::create_dir_all(library.join("__MACOSX/Kit")).unwrap();
        std::fs::write(library.join("__MACOSX/Kit/._old.wav"), b"x").unwrap();
        std::fs::write(library.join("Kit/old.wav"), &old).unwrap();
        // Le dossier n'est pas encore analysé : la vérification le prend quand même en compte.
        let probe = serde_json::json!({ "name": "kit", "files": [["old.wav", old.len()], ["new.wav", new.len() + 2]], "hashes": [format!("{:x}", Sha256::digest(&old)), null] });
        std::fs::rename(library.join("Kit"), library.join("kit")).unwrap();
        let checked = json(&app, &cookie, "POST", "/api/packs/check", probe).await;
        assert_eq!((checked["status"].as_str(), checked["send"].as_array().map(Vec::len)), (Some("partial"), Some(1)));
        scanned(&app).await;
        assert!(!library.join("__MACOSX").exists());
        let id = checked["pack"]["id"].as_i64().unwrap();
        let mut body = Vec::new();
        for (name, value) in [("name", "kit".to_string()), ("target", id.to_string())] {
            write!(body, "--LS\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").unwrap();
        }
        write!(body, "--LS\r\nContent-Disposition: form-data; name=\"files\"; filename=\"new.wav\"\r\n\r\n").unwrap();
        body.extend_from_slice(&new);
        body.extend_from_slice(b"\r\n--LS--\r\n");
        let published = call(&app, &cookie, "POST", "/api/packs", "multipart/form-data; boundary=LS", body).await.1;
        let published: serde_json::Value = serde_json::from_slice(&published).unwrap();
        assert_eq!((published["id"].as_i64(), published["count"].as_u64(), published["missing"].as_u64()), (Some(id), Some(1), Some(0)));
        scanned(&app).await;
        assert!(library.join("kit/new.wav").is_file() && !library.join("kit (2)").exists());
        assert_eq!(contents(&app, &cookie, id).await.len(), 2);
        finish_test(dir, app).await;
    }

    #[tokio::test]
    async fn a_compilation_gives_way_to_its_packs() {
        let (dir, app, cookie) = test_app().await;
        let library = dir.join("library");
        let (a, b) = (wav(500), wav(1000));
        for (path, data) in [("Trap/Neon/a.wav", &a), ("Trap/Dusk/b.wav", &b), ("Dusk/b.wav", &b)] {
            std::fs::create_dir_all(library.join(path).parent().unwrap()).unwrap();
            std::fs::write(library.join(path), data).unwrap();
        }
        scanned(&app).await;
        let listed = json(&app, &cookie, "GET", "/api/admin/tidy", serde_json::Value::Null).await;
        assert_eq!((listed[0]["name"].as_str(), listed[0]["sure"].as_bool()), (Some("Trap"), Some(true)));
        let found = json(&app, &cookie, "GET", "/api/samples?q=a", serde_json::Value::Null).await;
        let sample = found["items"].as_array().unwrap().iter().find(|s| s["name"] == "a").unwrap()["id"].as_i64().unwrap();
        app.db.lock().unwrap().execute("INSERT INTO favorites(user_id,sample_id) SELECT id,?1 FROM users", [sample]).unwrap();
        let done = json(&app, &cookie, "POST", "/api/admin/tidy", serde_json::json!({ "ids": [listed[0]["id"]] })).await;
        assert_eq!(done["moved"], 2);
        scanned(&app).await;
        assert!(!library.join("Trap").exists() && !library.join("Dusk (2)").exists());
        assert!(library.join("Neon/a.wav").is_file() && library.join("Dusk/b.wav").is_file());
        let packs = json(&app, &cookie, "GET", "/api/packs", serde_json::Value::Null).await;
        let named: Vec<(&str, &str, u64)> = packs.as_array().unwrap().iter()
            .map(|p| (p["name"].as_str().unwrap(), p["genre"].as_str().unwrap(), p["count"].as_u64().unwrap())).collect();
        assert_eq!(named, [("Dusk", "Trap", 1), ("Neon", "Trap", 1)]);
        let kept: i64 = app.db.lock().unwrap()
            .query_row("SELECT COUNT(*) FROM favorites f JOIN samples s ON s.id=f.sample_id WHERE s.id=?1 AND s.rel_path='Neon/a.wav' AND s.genre='Trap'", [sample], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, 1);
        finish_test(dir, app).await;
    }

    #[tokio::test]
    async fn older_imports_are_moved_into_the_samples_folder() {
        let (dir, app, cookie) = test_app().await;
        let data = wav(1000);
        let (_, published) = web_import(&app, &cookie, "Kit/kick.wav", &data).await;
        let pack = published["id"].as_i64().unwrap();
        scanned(&app).await;
        let old = dir.join("data/uploads").join(pack.to_string());
        std::fs::rename(dir.join("library/Kit"), &old).unwrap();
        app.db.lock().unwrap().execute("UPDATE packs SET dir=''", []).unwrap();
        crate::storage::startup(&app);
        assert_eq!(crate::storage::pack_dir(&app, pack), dir.join("library/Kit"));
        assert!(!old.exists());
        assert_eq!(contents(&app, &cookie, pack).await, [data]);
        finish_test(dir, app).await;
    }
}
