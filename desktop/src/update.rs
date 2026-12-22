//! Mise à jour automatique : l'installeur de la dernière release GitHub est téléchargé puis lancé en silence.

use crate::files;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

/// Version publiée, donnée par la construction de l'installeur ; absente d'une construction locale.
const BUILT: Option<&str> = option_env!("LEGABROWSER_VERSION");
const LATEST: &str = "https://api.github.com/repos/PRODR350/legabrowser/releases/latest";
const DOWNLOADS: &str = "https://github.com/PRODR350/legabrowser/releases/download/";
/// Note la dernière version lancée toute seule : un installeur qui échoue n'est pas relancé en boucle.
const TRIED: &str = "essai.txt";
pub const PERIOD: Duration = Duration::from_secs(6 * 3600);

pub type Version = [u32; 3];

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Clone)]
pub struct Ready {
    pub version: String,
    setup: PathBuf,
}

pub enum Checked {
    Current,
    Ready(Ready),
    Published(String),
}

/// Ce que fait l'installeur une fois l'application remplacée.
#[derive(Clone, Copy)]
pub enum Then {
    Show,
    Hide,
    /// L'utilisateur quittait : rien à rouvrir.
    Quit,
}

fn number(text: &str) -> Option<Version> {
    let mut parts = text.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

fn text(version: Version) -> String {
    version.map(|n| n.to_string()).join(".")
}

fn setup_name(version: Version) -> String {
    format!("LegaBrowser-Setup-{}.exe", text(version))
}

pub fn display_version() -> String {
    if let Some(version) = BUILT.and_then(number) { return text(version); }
    match option_env!("LEGABROWSER_DEV_BASE").and_then(number) {
        Some(version) => format!("{}-dev", text(version)),
        None => "Développement".into(),
    }
}

/// La version à remplacer, seulement pour une application posée par l'installeur.
pub fn current() -> Option<Version> {
    let installed = std::env::current_exe().ok()?.with_file_name("unins000.exe").is_file();
    installed.then(|| number(BUILT?)).flatten()
}

fn folder() -> PathBuf {
    files::app_cache().join("updates")
}

pub fn tried(ready: &Ready) -> bool {
    std::fs::read_to_string(folder().join(TRIED)).is_ok_and(|v| v == ready.version)
}

/// Installeur déjà téléchargé et jamais essayé : à poser avant d'ouvrir la fenêtre.
pub fn pending(current: Version) -> Option<Ready> {
    std::fs::read_dir(folder())
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let version = number(name.strip_prefix("LegaBrowser-Setup-")?.strip_suffix(".exe")?)?;
            (version > current).then(|| Ready { version: text(version), setup: entry.path() })
        })
        .filter(|ready| !tried(ready))
        .max_by_key(|ready| number(&ready.version))
}

fn newer(release: Release, current: Version) -> Option<(Version, Asset)> {
    let version = number(&release.tag_name).filter(|v| *v > current)?;
    let name = setup_name(version);
    let asset = release.assets.into_iter().find(|a| a.name == name && a.browser_download_url.starts_with(DOWNLOADS))?;
    Some((version, asset))
}

/// Vérifie la dernière version, puis prépare l'installation pour une application installée.
pub fn check(current: Option<Version>) -> Result<Checked> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent("LegaBrowser")
        .build();
    let answer = agent.get(LATEST).set("accept", "application/vnd.github+json").call()?;
    let release: Release = serde_json::from_reader(answer.into_reader())?;
    let published = number(&release.tag_name).context("Version publiée illisible")?;
    let Some(current) = current else { return Ok(Checked::Published(text(published))); };
    if published <= current {
        let _ = std::fs::remove_dir_all(folder());
        return Ok(Checked::Current);
    }
    let Some((version, asset)) = newer(release, current) else {
        return Ok(Checked::Published(text(published)));
    };
    let setup = folder().join(setup_name(version));
    if std::fs::metadata(&setup).map_or(true, |m| m.len() != asset.size) {
        std::fs::create_dir_all(folder())?;
        let part = setup.with_extension("part");
        let mut file = std::fs::File::create(&part)?;
        let body = agent.get(&asset.browser_download_url).call()?.into_reader();
        let written = std::io::copy(&mut body.take(asset.size + 1), &mut file)?;
        drop(file);
        if written != asset.size {
            bail!("installeur incomplet");
        }
        std::fs::rename(&part, &setup)?;
    }
    Ok(Checked::Ready(Ready { version: text(version), setup }))
}

/// Lance l'installeur ; l'appelant doit quitter aussitôt.
pub fn install(ready: &Ready, then: Then) -> Result<()> {
    let (window, reopen) = match then {
        Then::Show => ("/SILENT", "show"),
        Then::Hide => ("/VERYSILENT", "hidden"),
        Then::Quit => ("/VERYSILENT", "no"),
    };
    std::fs::write(folder().join(TRIED), &ready.version)?;
    std::process::Command::new(&ready.setup)
        .args([window, "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"])
        .arg(format!("/UPDATE={reopen}"))
        .spawn()
        .context("installeur impossible à lancer")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_release_from_the_repository_is_taken() {
        assert_eq!(number("v0.12.3"), Some([0, 12, 3]));
        assert_eq!(number("0.12"), None);
        assert_eq!(number("v1.2.3-rc1"), None);
        let release = |tag: &str, url: String| Release {
            tag_name: tag.into(),
            assets: vec![Asset { name: "LegaBrowser-Setup-0.12.0.exe".into(), browser_download_url: url, size: 1 }],
        };
        let good = || format!("{DOWNLOADS}v0.12.0/LegaBrowser-Setup-0.12.0.exe");
        assert!(newer(release("v0.12.0", good()), [0, 11, 0]).is_some());
        assert!(newer(release("v0.12.0", good()), [0, 12, 0]).is_none());
        assert!(newer(release("v0.13.0", good()), [0, 11, 0]).is_none());
        assert!(newer(release("v0.12.0", "https://exemple.test/LegaBrowser-Setup-0.12.0.exe".into()), [0, 11, 0]).is_none());
    }
}
