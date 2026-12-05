//! Réglages locaux et mise à disposition des fichiers pour FL Studio.

use anyhow::{anyhow, ensure, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Types que le serveur a le droit de déposer sur ce PC : des données, jamais un exécutable.
/// À garder aligné avec `server/src/formats.rs`.
const ALLOWED: &[&str] = &[
    "wav", "mp3", "flac", "ogg", "aif", "aiff", "m4a", "aifc", "aac", "opus", "wma", "caf", "w64",
    "fxp", "fxb", "vstpreset", "fst", "aupreset", "vital", "vitalbank", "vitaltable", "serumpreset",
    "nmsv", "nksf", "nksfx", "nki", "nkm", "nkb", "ens", "ism", "nrkt", "ksd", "nfm8", "h2p", "h4p",
    "syx", "sf2", "sf3", "sfz", "dspreset", "dslibrary", "exs", "adg", "adv", "ffp", "vpreset", "spf",
    "spf2", "sbf", "phaseplant", "phasebank", "multipass", "pgtx", "prt_omn", "mlt_omn", "bwpreset",
    "mxsnd", "mxgrp", "mxfx", "repatch", "pst", "helm", "nxp", "preset",
    "mid", "midi", "rmi", "kar", "fsc", "musicxml", "mxl", "mscz", "mscx", "gp", "gp3", "gp4", "gp5",
    "gpx", "sib", "dorico", "abc",
    "flp", "als", "alc", "alp", "cpr", "rpp", "ptx", "song", "bwproject", "rns", "reason", "mxprj",
    "zip", "rar", "7z",
];

#[derive(Deserialize, Clone)]
pub struct RemoteFile {
    pub id: i64,
    pub ticket: String,
    pub filename: String,
    pub root: String,
    pub rel_path: String,
    pub pack: String,
    pub size: u64,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Config {
    pub server_url: String,
    pub library_dir: Option<PathBuf>,
    pub save_dir: PathBuf,
}

/// Les premières versions rangeaient les fichiers dans « LegaSplice » : des projets FL y pointent.
fn default_save_dir() -> PathBuf {
    let documents = dirs::document_dir().unwrap_or_default();
    let former = documents.join("LegaSplice");
    if former.is_dir() { former } else { documents.join("LegaBrowser") }
}

/// LB_HOME isole réglages et cache, pour essayer l'application sans toucher à ceux du PC.
fn home(sub: &str, usual: Option<PathBuf>) -> PathBuf {
    match std::env::var_os("LB_HOME") {
        Some(dir) => PathBuf::from(dir).join(sub),
        None => usual.unwrap_or_else(std::env::temp_dir).join("LegaSplice"),
    }
}

pub fn config_path() -> PathBuf {
    home("config", dirs::config_dir()).join("config.json")
}

pub fn app_cache() -> PathBuf {
    home("cache", dirs::cache_dir())
}

/// "http://hôte:port" sans chemin ; None si ce n'est pas une adresse web.
pub fn is_local(url: &str) -> bool {
    origin(url).is_some_and(|o| {
        let host = o.split_once("://").map_or("", |(_, r)| r);
        let host = host.rsplit_once(':').filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit())).map_or(host, |(h, _)| h);
        matches!(host, "localhost" | "127.0.0.1" | "[::1]")
    })
}

pub fn origin(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let host = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    let valid = !host.is_empty() && !host.contains(['@', '\\', ' ', '"']);
    ((scheme == "http" || scheme == "https") && valid).then(|| format!("{scheme}://{host}"))
}

/// Lien d'une page web, qu'on peut confier au navigateur. Tout autre texte pourrait faire lancer un
/// programme par le système.
pub fn web_link(url: &str) -> Option<&str> {
    let plain = url.len() <= 2000 && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    (plain && origin(url).is_some()).then_some(url)
}

/// Agent partagé : réutilise les connexions et essaie IPv4 d'abord, car sous Windows
/// un « localhost » résolu en ::1 sans écoute coûte environ 2 s avant chaque glisser.
pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(Duration::from_secs(60))
            .redirects(0)
            .resolver(|address: &str| {
                let mut found: Vec<SocketAddr> = address.to_socket_addrs()?.collect();
                found.sort_by_key(SocketAddr::is_ipv6);
                Ok(found)
            })
            .build()
    })
}

pub fn reachable(url: &str) -> bool {
    agent()
        .get(&format!("{url}/health"))
        .timeout(Duration::from_secs(3))
        .call()
        .is_ok_and(|r| r.status() == 200)
}

/// Un composant de chemin venu du serveur ne doit ni sortir du dossier ni poser problème à Windows.
pub fn component(s: &str) -> Result<String> {
    let s: String = s
        .chars()
        .map(|c| if c.is_control() || "<>:\"|?*\\/".contains(c) { '_' } else { c })
        .collect();
    let s = s.trim().trim_end_matches(['.', ' ']);
    ensure!(!s.is_empty() && s != "..", "nom de fichier refusé");
    Ok(s.to_string())
}

/// Dossier d'un pack sous le dossier principal vu depuis ce PC. `rel` vient du serveur : aucun nom
/// n'est retouché, et seul un dossier existant est accepté.
pub fn pack_folder(library: &Path, rel: &str) -> Option<PathBuf> {
    let mut p = library.to_path_buf();
    for part in rel.split('/').filter(|s| !s.is_empty()) {
        if component(part).ok()? != part {
            return None;
        }
        p.push(part);
    }
    p.is_dir().then_some(p)
}

pub fn has_size(p: &Path, size: u64) -> bool {
    fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == size)
}

pub fn is_allowed(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| ALLOWED.contains(&e.to_ascii_lowercase().as_str()))
}

impl Config {
    pub fn load() -> Config {
        fs::read(config_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| Config {
                server_url: "http://localhost:8787".into(),
                library_dir: None,
                save_dir: default_save_dir(),
            })
    }

    pub fn store(&self) -> Result<()> {
        let p = config_path();
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    pub fn describe(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "config",
            "server_url": self.server_url,
            "library_dir": self.library_dir,
            "save_dir": self.save_dir,
        })
    }

    /// Fichier d'origine dans le dossier principal lié, s'il est présent sur ce PC.
    pub fn original(&self, f: &RemoteFile) -> Option<PathBuf> {
        if f.root != "lib" || !is_allowed(&f.rel_path) {
            return None;
        }
        let mut p = self.library_dir.clone()?;
        for part in f.rel_path.split('/') {
            p.push(component(part).ok()?);
        }
        has_size(&p, f.size).then_some(p)
    }

    /// Emplacement définitif : FL Studio mémorise ce chemin dans le projet.
    fn destination(&self, f: &RemoteFile) -> Result<PathBuf> {
        ensure!(is_allowed(&f.filename), "type de fichier refusé");
        let mut p = self.save_dir.join(component(&f.pack)?);
        let parts: Vec<&str> = f.rel_path.split('/').collect();
        // Le premier niveau désigne le pack, le dernier le fichier.
        for part in parts.iter().take(parts.len().saturating_sub(1)).skip(1) {
            p.push(component(part)?);
        }
        let name = component(&f.filename)?;
        let target = p.join(&name);
        if !target.exists() || has_size(&target, f.size) {
            return Ok(target);
        }
        let (stem, ext) = name.rsplit_once('.').ok_or_else(|| anyhow!("extension absente"))?;
        Ok(p.join(format!("{stem} ({}).{ext}", f.id)))
    }

    fn cached(&self, f: &RemoteFile) -> PathBuf {
        let key: String = self.server_url.chars().filter(char::is_ascii_alphanumeric).collect();
        app_cache().join("files").join(key).join(format!("{}-{}", f.id, f.size))
    }

    fn download(&self, f: &RemoteFile) -> Result<PathBuf> {
        let target = self.cached(f);
        if has_size(&target, f.size) {
            return Ok(target);
        }
        ensure!(f.ticket.chars().all(|c| c.is_ascii_hexdigit()), "ticket invalide");
        fs::create_dir_all(target.parent().unwrap())?;
        let part = target.with_extension(format!("{:?}.part", std::thread::current().id()));
        let response = agent().get(&format!("{}/api/tickets/{}", self.server_url, f.ticket)).call()?;
        std::io::copy(&mut response.into_reader(), &mut fs::File::create(&part)?)?;
        if !has_size(&part, f.size) {
            let _ = fs::remove_file(&part);
            return Err(anyhow!("téléchargement incomplet"));
        }
        if let Err(e) = fs::rename(&part, &target) {
            let _ = fs::remove_file(&part);
            ensure!(has_size(&target, f.size), "{e}");
        }
        Ok(target)
    }

    fn place(&self, source: &Path, f: &RemoteFile) -> Result<PathBuf> {
        let target = self.destination(f)?;
        if !has_size(&target, f.size) {
            fs::create_dir_all(target.parent().unwrap())?;
            fs::copy(source, &target)?;
        }
        Ok(target)
    }

    /// Chemin utilisable immédiatement, sans réseau.
    pub fn ready(&self, f: &RemoteFile) -> Option<PathBuf> {
        if let Some(p) = self.original(f) {
            return Some(p);
        }
        let target = self.destination(f).ok()?;
        if has_size(&target, f.size) {
            return Some(target);
        }
        let cached = self.cached(f);
        has_size(&cached, f.size).then(|| self.place(&cached, f).ok()).flatten()
    }

    /// Anticipe le téléchargement au clic, sans remplir le dossier de sauvegarde.
    pub fn prefetch(&self, f: &RemoteFile) -> Result<()> {
        if self.original(f).is_none() {
            self.download(f)?;
        }
        Ok(())
    }

    pub fn fetch(&self, f: &RemoteFile) -> Result<PathBuf> {
        match self.original(f) {
            Some(p) => Ok(p),
            None => self.place(&self.download(f)?, f),
        }
    }

    pub fn save(&self, f: &RemoteFile) -> Result<PathBuf> {
        match self.original(f) {
            Some(p) => self.place(&p, f),
            None => self.place(&self.download(f)?, f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_folder_stays_inside_the_library() {
        let root = std::env::temp_dir().join(format!("lb-pack-folder-{}", std::process::id()));
        fs::create_dir_all(root.join("lib/Kit (2)/Kicks")).unwrap();
        fs::write(root.join("lib/outil.exe"), b"x").unwrap();
        let lib = root.join("lib");
        assert_eq!(pack_folder(&lib, "Kit (2)"), Some(lib.join("Kit (2)")));
        assert_eq!(pack_folder(&lib, ""), Some(lib.clone()));
        for refused in ["..", "../lib", "Kit (2)/..", "C:", "Absent", "outil.exe", "a\\b", "."] {
            assert_eq!(pack_folder(&lib, refused), None, "{refused}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    fn file(pack: &str, rel: &str, name: &str) -> RemoteFile {
        RemoteFile {
            id: 1,
            ticket: "ab".into(),
            filename: name.into(),
            root: "up".into(),
            rel_path: rel.into(),
            pack: pack.into(),
            size: 4,
        }
    }

    #[test]
    fn destinations_stay_inside() {
        let c = Config { server_url: "http://x".into(), library_dir: None, save_dir: PathBuf::from("save") };
        let p = c.destination(&file("My Pack", "3/Kicks/k.wav", "k.wav")).unwrap();
        assert_eq!(p, Path::new("save").join("My Pack").join("Kicks").join("k.wav"));
        assert!(c.destination(&file("..", "3/k.wav", "k.wav")).is_err());
        assert!(c.destination(&file("p", "3/../k.wav", "k.wav")).is_err());
        assert!(c.destination(&file("p", "3/k.exe", "k.exe")).is_err());
        assert!(c.destination(&file("p", "3/Song.flp", "Song.flp")).is_ok());
        assert!(c.destination(&file("p", "3/Bass.SerumPreset", "Bass.SerumPreset")).is_ok());
    }

    #[test]
    fn origins() {
        assert_eq!(origin("HTTP://LocalHost:8787/a#b").as_deref(), Some("http://localhost:8787"));
        assert_eq!(origin("file:///c:/x"), None);
        assert_eq!(origin("http://a@evil.com"), None);
    }

    #[test]
    fn local_servers() {
        assert!(is_local("http://localhost:8787"));
        assert!(is_local("http://127.0.0.1"));
        assert!(is_local("http://[::1]:8787/"));
        assert!(!is_local("http://192.168.1.5:8787"));
        assert!(!is_local("http://localhost.evil.com"));
    }
}
