//! Réglages locaux et mise à disposition des fichiers pour FL Studio.

use anyhow::{ensure, Result};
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
    pub root: String,
    pub rel_path: String,
    #[serde(default)]
    pub disk_rel_path: Option<String>,
    #[serde(default)]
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

    /// Fichier d'origine dans le dossier partagé. L'index peut garder une ancienne taille.
    pub fn original(&self, f: &RemoteFile) -> Option<PathBuf> {
        if f.root != "lib" && f.root != "up" { return None; }
        let library = self.library_dir.as_ref()?;
        let mut candidates = Vec::new();
        if let Some(rel) = f.disk_rel_path.as_deref() { candidates.push(rel.to_string()); }
        if f.root == "lib" { candidates.push(f.rel_path.clone()); }
        if f.root == "up" {
            if let Some((_, inside)) = f.rel_path.split_once('/') {
                candidates.push(format!("{}/{inside}", f.pack));
            }
        }
        let mut existing = None;
        for rel in candidates {
            if !is_allowed(&rel) { continue; }
            let mut path = library.clone();
            let mut valid = true;
            for part in rel.split('/') {
                if component(part).ok().as_deref() != Some(part) { valid = false; break; }
                path.push(part);
            }
            if valid && path.is_file() {
                if has_size(&path, f.size) { return Some(path); }
                if existing.is_none() { existing = Some(path); }
            }
        }
        existing
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_file_on_linked_disk_is_used_without_a_copy() {
        let root = std::env::temp_dir().join(format!("lb-shared-file-{}", std::process::id()));
        let file = root.join("Neon Kit/Kicks/Kick.wav");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"sample").unwrap();
        let config = Config { server_url: "http://server:8787".into(), library_dir: Some(root.clone()), save_dir: root.join("unused") };
        let sample = RemoteFile { root: "up".into(), rel_path: "42/Kicks/Kick.wav".into(),
            disk_rel_path: Some("Neon Kit/Kicks/Kick.wav".into()), pack: "Neon Kit".into(), size: 6 };
        assert_eq!(config.original(&sample), Some(file));
        assert!(!config.save_dir.exists());
        fs::remove_dir_all(root).unwrap();
    }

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
