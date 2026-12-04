//! Garde l'onglet FL à jour avec le serveur et envoie ce qui est déposé dans « À envoyer ».
//! Rien n'est jamais supprimé ni écrasé sur ce PC : des projets FL peuvent pointer sur ces fichiers.

use crate::files::{self, Config, RemoteFile};
use crate::fl;
use anyhow::{anyhow, ensure, Context, Result};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PERIOD: Duration = Duration::from_secs(20);
/// Un fichier encore en cours d'export change : il n'est envoyé qu'une fois au repos.
const SETTLE: Duration = Duration::from_secs(8);
const LOOSE_PACK: &str = "Envois FL";
const BATCH: usize = 200;
const WAITING: &str = "En attente : ouvre LegaBrowser et connecte-toi";

#[derive(Deserialize)]
struct Item {
    id: i64,
    filename: String,
    root: String,
    rel_path: String,
    pack: String,
    size: u64,
    family: String,
    category: String,
    #[serde(default)]
    plugins: Vec<String>,
    status: i64,
}

#[derive(Deserialize)]
struct Page {
    total: u64,
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Collection {
    id: i64,
    name: String,
}

fn token_path() -> PathBuf {
    files::config_path().with_file_name("device.token")
}

fn token(server: &str) -> Option<String> {
    let saved = fs::read_to_string(token_path()).ok()?;
    let (owner, token) = saved.split_once('\n')?;
    (owner == server && !token.is_empty()).then(|| token.to_string())
}

/// Enregistre la session de ce PC (vide à la déconnexion) et ferme la précédente sur le serveur.
pub fn set_token(server: &str, next: &str) -> Result<()> {
    ensure!(next.chars().all(|c| c.is_ascii_alphanumeric()), "jeton invalide");
    let previous = token(server);
    let path = token_path();
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, format!("{server}\n{next}"))?;
    if let Some(old) = previous.filter(|p| p != next) {
        let _ = files::agent().post(&format!("{server}/api/auth/logout")).set("Cookie", &cookie(&old)).call();
    }
    Ok(())
}

fn cookie(token: &str) -> String {
    format!("ls_session={token}")
}

fn status_path() -> PathBuf {
    files::app_cache().join("sync.txt")
}

pub fn last_status() -> String {
    fs::read_to_string(status_path()).unwrap_or_default()
}

fn set_status(status: &str) {
    let _ = fs::create_dir_all(files::app_cache());
    let _ = fs::write(status_path(), status);
}

/// Une seule instance synchronise : la fenêtre principale ou le processus d'arrière-plan.
fn lock() -> Option<fs::File> {
    fs::create_dir_all(files::app_cache()).ok()?;
    let mut options = fs::OpenOptions::new();
    options.create(true).write(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    options.open(files::app_cache().join("sync.lock")).ok()
}

pub fn run() -> ! {
    let mut held = None;
    loop {
        if held.is_none() {
            held = lock();
        }
        if held.is_some() && fl::installed() {
            match cycle(&Config::load()) {
                Ok(summary) => set_status(&summary),
                Err(e) => set_status(&format!("{e:#}")),
            }
        }
        std::thread::sleep(PERIOD);
    }
}

fn cycle(config: &Config) -> Result<String> {
    fl::refresh(config)?;
    let token = token(&config.server_url).context(WAITING)?;
    let server = Server { config, token };
    let sent = server.send_outbox();
    let (added, failed) = server.pull()?;
    let mut summary = format!("À jour ({added} nouveau(x) fichier(s))");
    if let Some(e) = failed {
        summary = format!("{added} nouveau(x), certains en échec : {e}");
    }
    match sent {
        Ok(0) => {}
        Ok(n) => summary += &format!(" · {n} envoyé(s)"),
        Err(e) => summary += &format!(" · envoi refusé : {e:#}"),
    }
    Ok(summary)
}

fn explain(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(401, _) => anyhow!(WAITING),
        ureq::Error::Status(code, response) => {
            let body: serde_json::Value = serde_json::from_reader(response.into_reader()).unwrap_or_default();
            anyhow!("{}", body["error"].as_str().map_or_else(|| format!("le serveur répond {code}"), str::to_string))
        }
        _ => anyhow!("serveur injoignable"),
    }
}

fn family_folder(family: &str) -> &'static str {
    match family {
        "preset" => fl::PRESETS,
        "midi" => fl::MIDI,
        "project" => fl::PROJECTS,
        "archive" => fl::ARCHIVES,
        _ => fl::SAMPLES,
    }
}

fn title(category: &str) -> String {
    if category == "autre" {
        return "Autres".into();
    }
    let mut chars = category.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// Rangement d'un fichier importé : comme les onglets Sounds et Presets de FL.
fn upload_folder(item: &Item) -> Vec<String> {
    let mut parts = vec![family_folder(&item.family).to_string()];
    match item.family.as_str() {
        "audio" => parts.push(title(&item.category)),
        "preset" => parts.push(item.plugins.first().cloned().unwrap_or_else(|| "Autres".into())),
        _ => {}
    }
    parts.push(item.pack.clone());
    let inside: Vec<&str> = item.rel_path.split('/').collect();
    parts.extend(inside.iter().take(inside.len().saturating_sub(1)).skip(1).map(|s| s.to_string()));
    parts
}

/// Chemin à créer, ou None si le fichier est déjà là.
fn wanted(dir: &Path, item: &Item) -> Result<Option<PathBuf>> {
    ensure!(files::is_allowed(&item.filename), "type de fichier refusé");
    let name = files::component(&item.filename)?;
    let first = dir.join(&name);
    if !first.exists() {
        return Ok(Some(first));
    }
    if files::has_size(&first, item.size) {
        return Ok(None);
    }
    let (stem, ext) = name.rsplit_once('.').context("extension absente")?;
    let second = dir.join(format!("{stem} ({}).{ext}", item.id));
    Ok((!second.exists()).then_some(second))
}

struct Pending {
    path: PathBuf,
    name: String,
    size: u64,
    key: String,
    stamp: String,
}

/// Corps multipart lu au fil de l'envoi, sans charger les fichiers en mémoire.
struct Body(VecDeque<Box<dyn Read>>);

impl Read for Body {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        while let Some(part) = self.0.front_mut() {
            let n = part.read(buffer)?;
            if n > 0 || buffer.is_empty() {
                return Ok(n);
            }
            self.0.pop_front();
        }
        Ok(0)
    }
}

fn multipart(boundary: &str, pack: &str, files: &[Pending]) -> Result<(Body, u64)> {
    let mut parts: VecDeque<Box<dyn Read>> = VecDeque::new();
    let mut length = 0u64;
    let mut text = |parts: &mut VecDeque<Box<dyn Read>>, s: String| {
        length += s.len() as u64;
        parts.push_back(Box::new(Cursor::new(s.into_bytes())));
    };
    // Les champs précèdent les fichiers : le serveur les lit dans l'ordre.
    for (name, value) in [("name", pack), ("visibility", "shared"), ("keep_zip", "1"), ("append", "1")] {
        text(&mut parts, format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"));
    }
    let mut data = 0u64;
    for f in files {
        let name = f.name.replace(['"', '\r', '\n'], "_");
        text(&mut parts, format!("--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"));
        parts.push_back(Box::new(fs::File::open(&f.path)?.take(f.size)));
        data += f.size;
        text(&mut parts, "\r\n".into());
    }
    text(&mut parts, format!("--{boundary}--\r\n"));
    Ok((Body(parts), length + data))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(t) if t.is_dir() => walk(&entry.path(), out),
            Ok(t) if t.is_file() => out.push(entry.path()),
            _ => {}
        }
    }
}

/// Les images partent avec leur pack pour lui servir de couverture ; elles ne sont jamais retéléchargées.
fn is_image(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| ["jpg", "jpeg", "png", "webp", "gif", "bmp"].iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Fichiers de « À envoyer » prêts et pas encore envoyés, groupés par pack (premier sous-dossier).
fn pending(outbox: &Path, server: &str, sent: &HashMap<String, String>) -> BTreeMap<String, Vec<Pending>> {
    let mut found = Vec::new();
    walk(outbox, &mut found);
    let mut packs: BTreeMap<String, Vec<Pending>> = BTreeMap::new();
    for path in found {
        let Ok(meta) = fs::metadata(&path) else { continue };
        let Ok(modified) = meta.modified() else { continue };
        let Ok(relative) = path.strip_prefix(outbox) else { continue };
        let relative = relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
        let settled = SystemTime::now().duration_since(modified).is_ok_and(|age| age >= SETTLE);
        if meta.len() == 0 || !settled || !(files::is_allowed(&relative) || is_image(&relative)) {
            continue;
        }
        let seconds = modified.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let key = format!("{server}|{}", path.display());
        let stamp = format!("{}:{seconds}", meta.len());
        if sent.get(&key) == Some(&stamp) {
            continue;
        }
        let (pack, name) = relative.split_once('/').unwrap_or((LOOSE_PACK, relative.as_str()));
        let (pack, name) = (pack.to_string(), name.to_string());
        packs.entry(pack).or_default().push(Pending { path, name, size: meta.len(), key, stamp });
    }
    packs
}

struct Server<'a> {
    config: &'a Config,
    token: String,
}

impl Server<'_> {
    fn get(&self, path: &str) -> Result<ureq::Response> {
        files::agent()
            .get(&format!("{}{path}", self.config.server_url))
            .set("Cookie", &cookie(&self.token))
            .call()
            .map_err(explain)
    }

    fn list(&self, query: &str) -> Result<Vec<Item>> {
        let mut all = Vec::new();
        loop {
            let path = format!("/api/samples?{query}&sort=added&limit=500&offset={}", all.len());
            let page: Page = serde_json::from_reader(self.get(&path)?.into_reader())?;
            let done = page.items.is_empty();
            all.extend(page.items);
            if done || all.len() as u64 >= page.total {
                return Ok(all);
            }
        }
    }

    fn jobs(&self) -> Result<Vec<(Vec<String>, Item)>> {
        let mut jobs = Vec::new();
        // Avant analyse (status 0), catégorie et VST ne sont pas encore fiables.
        jobs.extend(self.list("root=up")?.into_iter().filter(|i| i.status != 0).map(|i| (upload_folder(&i), i)));
        for i in self.list("favorite=1")? {
            jobs.push((vec![fl::FAVORITES.into(), family_folder(&i.family).into()], i));
        }
        let collections: Vec<Collection> = serde_json::from_reader(self.get("/api/collections")?.into_reader())?;
        for c in collections {
            for i in self.list(&format!("collection={}", c.id))? {
                jobs.push((vec![fl::COLLECTIONS.into(), c.name.clone()], i));
            }
        }
        Ok(jobs)
    }

    /// Renvoie le nombre de fichiers ajoutés et la première erreur rencontrée.
    fn pull(&self) -> Result<(usize, Option<String>)> {
        let mirror = fl::mirror_dir(self.config);
        let mut have: HashMap<i64, PathBuf> = HashMap::new();
        let (mut added, mut failed, mut streak) = (0, None, 0);
        for (folder, item) in self.jobs()? {
            let result = (|| -> Result<bool> {
                let mut dir = mirror.clone();
                for part in &folder {
                    dir.push(files::component(part)?);
                }
                let Some(target) = wanted(&dir, &item)? else {
                    let present = dir.join(files::component(&item.filename)?);
                    if files::has_size(&present, item.size) {
                        have.insert(item.id, present);
                    }
                    return Ok(false);
                };
                self.bring(&item, &target, have.get(&item.id))?;
                have.insert(item.id, target);
                Ok(true)
            })();
            match result {
                Ok(new) => {
                    added += usize::from(new);
                    streak = 0;
                }
                Err(e) => {
                    failed.get_or_insert_with(|| format!("{} : {e:#}", item.filename));
                    streak += 1;
                    if streak == 5 {
                        break;
                    }
                }
            }
        }
        Ok((added, failed))
    }

    fn bring(&self, item: &Item, target: &Path, copy: Option<&PathBuf>) -> Result<()> {
        fs::create_dir_all(target.parent().unwrap())?;
        let part = target.with_extension("lbpart");
        let remote = RemoteFile {
            id: item.id,
            ticket: String::new(),
            filename: item.filename.clone(),
            root: item.root.clone(),
            rel_path: item.rel_path.clone(),
            pack: item.pack.clone(),
            size: item.size,
        };
        let result = (|| -> Result<()> {
            match copy.cloned().or_else(|| self.config.original(&remote)) {
                Some(source) => {
                    fs::copy(source, &part)?;
                }
                None => {
                    let response = self.get(&format!("/api/samples/{}/download?sync=1", item.id))?;
                    std::io::copy(&mut response.into_reader(), &mut fs::File::create(&part)?)?;
                }
            }
            ensure!(files::has_size(&part, item.size), "téléchargement incomplet");
            fs::rename(&part, target)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&part);
        }
        result
    }

    fn send_outbox(&self) -> Result<usize> {
        let ledger = files::app_cache().join("sent.json");
        let mut sent: HashMap<String, String> =
            fs::read(&ledger).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let outbox = fl::mirror_dir(self.config).join(fl::OUTBOX);
        let mut count = 0;
        let mut refused = None;
        for (pack, list) in pending(&outbox, &self.config.server_url, &sent) {
            for batch in list.chunks(BATCH) {
                let boundary = format!("lb{:x}", SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos());
                let (body, length) = multipart(&boundary, &pack, batch)?;
                let response = files::agent()
                    .post(&format!("{}/api/packs", self.config.server_url))
                    .set("Cookie", &cookie(&self.token))
                    .set("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
                    .set("Content-Length", &length.to_string())
                    .send(body);
                match response {
                    Ok(_) => count += batch.len(),
                    // Des images seules attendent que leur pack existe.
                    Err(ureq::Error::Status(400, _)) if batch.iter().all(|f| is_image(&f.name)) => continue,
                    // Refus définitif : inutile de renvoyer les mêmes octets toutes les 20 secondes.
                    Err(e @ ureq::Error::Status(400 | 413, _)) => refused = Some(explain(e)),
                    Err(e) => return Err(explain(e)),
                }
                sent.extend(batch.iter().map(|f| (f.key.clone(), f.stamp.clone())));
                fs::create_dir_all(files::app_cache())?;
                fs::write(&ledger, serde_json::to_vec(&sent)?)?;
            }
        }
        refused.map_or(Ok(count), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(family: &str, rel: &str) -> Item {
        Item {
            id: 4,
            filename: "a.wav".into(),
            root: "up".into(),
            rel_path: rel.into(),
            pack: "P".into(),
            size: 3,
            family: family.into(),
            category: "kick".into(),
            plugins: vec!["Serum".into()],
            status: 1,
        }
    }

    #[test]
    fn folders_follow_family() {
        assert_eq!(upload_folder(&item("audio", "7/Drums/a.wav")), ["Samples", "Kick", "P", "Drums"]);
        assert_eq!(upload_folder(&item("preset", "7/a.wav")), ["Presets & banques", "Serum", "P"]);
        assert_eq!(upload_folder(&item("project", "7/a.wav")), ["Projets", "P"]);
    }

    #[test]
    fn existing_files_are_never_replaced() {
        let dir = std::env::temp_dir().join(format!("lb-wanted-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let i = item("audio", "7/a.wav");
        assert_eq!(wanted(&dir, &i).unwrap(), Some(dir.join("a.wav")));
        fs::write(dir.join("a.wav"), "abc").unwrap();
        assert_eq!(wanted(&dir, &i).unwrap(), None);
        fs::write(dir.join("a.wav"), "modified").unwrap();
        assert_eq!(wanted(&dir, &i).unwrap(), Some(dir.join("a (4).wav")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn multipart_length_matches_body() {
        let path = std::env::temp_dir().join(format!("lb-part-{}", std::process::id()));
        fs::write(&path, "data").unwrap();
        let files = [Pending { path: path.clone(), name: "é\".wav".into(), size: 4, key: String::new(), stamp: String::new() }];
        let (mut body, length) = multipart("b", "Pack", &files).unwrap();
        let mut bytes = Vec::new();
        body.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.len() as u64, length);
        drop(body);
        fs::remove_file(path).unwrap();
    }
}
