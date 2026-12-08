//! Onglet « LegaBrowser » du navigateur de FL Studio et bouton d'envoi dans son menu Tools.

use crate::files::Config;
use anyhow::{ensure, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Icône d'usine de FL la plus proche du logo Lega ; FL n'accepte pas d'image pour un onglet.
const TAB_ICON: &str = "TabIcon=-512";
const OLD_TAB_ICON: &str = "TabIcon=-713";
/// Dossiers ajoutés à la main à l'onglet, un « Nom=chemin » par ligne.
const EXTRAS: &str = "Dossiers en plus.txt";

const TAB_FILE: &str = "Tab_LegaBrowser.tabconfig";
const TOOL_NAME: &str = "LegaBrowser - Envoyer un fichier";
pub const UPLOADER: &str = "LegaBrowser Upload.exe";

pub fn mirror_dir(config: &Config) -> PathBuf {
    config.save_dir.join("Onglet FL")
}

/// Dossier « Browser » des réglages utilisateur de FL Studio.
fn browser_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("LB_FL_BROWSER") {
        return PathBuf::from(p);
    }
    shared_data()
        .unwrap_or_else(|| dirs::document_dir().unwrap_or_default().join("Image-Line"))
        .join("FL Studio")
        .join("Settings")
        .join("Browser")
}

#[cfg(windows)]
fn shared_data() -> Option<PathBuf> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"SOFTWARE\Image-Line\Shared\Paths").ok()?;
    let path: String = key.get_value("Shared data").ok()?;
    Some(PathBuf::from(path))
}
#[cfg(not(windows))]
fn shared_data() -> Option<PathBuf> {
    None
}

fn tab_path() -> PathBuf {
    browser_dir().join("UserTabs").join(TAB_FILE)
}

pub fn installed() -> bool {
    tab_path().is_file()
}

fn roots(config: &Config) -> Vec<(String, PathBuf)> {
    let mirror = mirror_dir(config);
    // FL ne sait ouvrir qu'un chemin de fichiers. Le dossier doit déjà être
    // accessible depuis Windows, sans miroir local de la bibliothèque.
    let mut list = Vec::new();
    if let Some(library) = config.library_dir.as_ref().filter(|p| p.is_dir()) {
        list.push(("Samples du serveur".into(), library.clone()));
    }
    list.extend(extras(&mirror));
    list
}

/// Pas de test d'existence : un partage réseau éteint bloquerait et ferait disparaître l'entrée.
fn extras(mirror: &Path) -> Vec<(String, PathBuf)> {
    let text = fs::read_to_string(mirror.join(EXTRAS)).unwrap_or_default();
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, path)| (name.trim().to_string(), PathBuf::from(path.trim())))
        .filter(|(name, path)| !name.is_empty() && !path.as_os_str().is_empty())
        .collect()
}

fn data_folders(roots: &[(String, PathBuf)]) -> String {
    let mut s = format!("[DataFolders]\r\nCount={}\r\n", roots.len());
    for (i, (name, path)) in roots.iter().enumerate() {
        s += &format!("FolderName_{i}={name}\r\nNodePathID_{i}=0\r\nNodePath_{i}={}\r\n", path.display());
    }
    s + "\r\n"
}

fn new_tab(roots: &[(String, PathBuf)], position: u32) -> String {
    let options = [
        "Version=1", "StateName=LegaBrowser", "TabType=2", "Frozen=0", "SortBy=0",
        // Extensions et types inconnus visibles : presets tiers et archives n'apparaîtraient pas sinon.
        "ShowExt=1", "ShowAllFiles=1", "ShowOneOnly=0", "Zoom=2", "ShowFolderIcons=1", "SortByGroup=1",
        "ShowParentFolders=0", "ShowMissingFiles=1", "TabColor=$FF8B6CFF", "CustomTabColor=1", TAB_ICON,
        "TabName=LegaBrowser", "ViewIndex=0", "Hidden=0", "ScrollerPos=0", "ShowPreview=1", "ShowSampleWav=0",
        "ShowThumbnails=1",
    ]
    .join("\r\n");
    format!(
        "\u{feff}[Options]\r\n{options}\r\nLastTabIndex={position}\r\nFilterTags=\r\nFilterText=\r\nFilterExt=\r\n\
         TabWidth=420\r\nTabHeight=900\r\nRememberTabSize=0\r\nTabAspectCoef=0\r\nViews=0|1|3\r\n\r\n\
         [Data]\r\nDataType=0\r\nBaseNodeType=0\r\n\r\n{}[Folders]\r\nCount=0\r\n",
        data_folders(roots)
    )
}

/// Remplace les seules racines : couleur, zoom et position réglés dans FL sont conservés.
fn with_roots(existing: &str, roots: &[(String, PathBuf)]) -> Option<String> {
    let start = existing.find("[DataFolders]")?;
    let end = existing[start + 1..].find("\n[").map_or(existing.len(), |i| start + 2 + i);
    Some(format!("{}{}{}", &existing[..start], data_folders(roots), &existing[end..]))
}

fn next_position(browser: &Path) -> u32 {
    [browser.to_path_buf(), browser.join("UserTabs")]
        .iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter(|e| e.file_name() != TAB_FILE && e.path().extension().is_some_and(|x| x == "tabconfig"))
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        .filter_map(|s| s.lines().find_map(|l| l.strip_prefix("LastTabIndex=")?.trim().parse::<u32>().ok()))
        .max()
        .map_or(7, |n| n + 1)
}

fn write_tab(config: &Config) -> Result<()> {
    let browser = browser_dir();
    let path = tab_path();
    let roots = roots(config);
    let current = fs::read_to_string(&path).ok();
    let next = current
        .as_deref()
        .and_then(|c| with_roots(c, &roots))
        .map(|tab| tab.replace(OLD_TAB_ICON, TAB_ICON))
        .unwrap_or_else(|| new_tab(&roots, next_position(&browser)));
    if current.as_deref() != Some(next.as_str()) {
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, next)?;
    }
    Ok(())
}

pub fn install(config: &Config) -> Result<()> {
    ensure!(config.library_dir.as_ref().is_some_and(|p| p.is_dir()),
        "Monte d'abord le disque du serveur ou lie son dossier réseau");
    ensure!(
        browser_dir().parent().is_some_and(Path::is_dir),
        "FL Studio introuvable : lance-le une fois puis réessaie"
    );
    write_tab(config).context("onglet FL non écrit")?;
    register_tool().context("menu Tools de FL non modifié")
}

/// Suit les changements de dossiers, seulement si l'onglet est déjà installé.
pub fn refresh(config: &Config) -> Result<()> {
    if installed() {
        write_tab(config)?;
    }
    Ok(())
}

/// Retire l'onglet et l'entrée de menu ; les fichiers synchronisés restent, des projets les utilisent.
pub fn uninstall() -> Result<()> {
    if installed() {
        fs::remove_file(tab_path())?;
    }
    unregister_tool()
}

/// FL Studio range les huit « External tools » dans le registre.
#[cfg(windows)]
fn tool_slots() -> Vec<(winreg::RegKey, String)> {
    use winreg::{enums::*, RegKey};
    if std::env::var_os("LB_FL_BROWSER").is_some() {
        return Vec::new();
    }
    let root = RegKey::predef(HKEY_CURRENT_USER);
    (0..8)
        .filter_map(|i| {
            let (key, _) = root.create_subkey(format!(r"SOFTWARE\Image-Line\Shared\FL Studio tools\{i}")).ok()?;
            let name = key.get_value::<String, _>("Name").unwrap_or_default();
            Some((key, name))
        })
        .collect()
}

#[cfg(windows)]
fn register_tool() -> Result<()> {
    let uploader = std::env::current_exe()?.with_file_name(UPLOADER);
    let slots = tool_slots();
    if !uploader.is_file() || slots.is_empty() {
        return Ok(());
    }
    let slot = slots
        .iter()
        .find(|s| s.1.starts_with("LegaBrowser"))
        .or_else(|| slots.iter().find(|(k, name)| name.is_empty() && k.get_value::<String, _>("FileName").unwrap_or_default().is_empty()))
        .context("les huit emplacements « External tools » sont pris")?;
    slot.0.set_value("Name", &TOOL_NAME)?;
    slot.0.set_value("FileName", &uploader.to_string_lossy().into_owned())?;
    slot.0.set_value("Params", &"0")?;
    Ok(())
}

#[cfg(windows)]
fn unregister_tool() -> Result<()> {
    for (key, _) in tool_slots().into_iter().filter(|s| s.1.starts_with("LegaBrowser")) {
        key.set_value("Name", &"")?;
        key.set_value("FileName", &"")?;
        key.set_value("Params", &"0")?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn register_tool() -> Result<()> {
    Ok(())
}
#[cfg(not(windows))]
fn unregister_tool() -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_keeps_user_options_when_roots_change() {
        let first = new_tab(&[("Samples".into(), PathBuf::from("a"))], 7);
        assert!(first.starts_with("\u{feff}[Options]\r\n"));
        let tweaked = first.replace("Zoom=2", "Zoom=4").replace("[Folders]\r\nCount=0", "[Folders]\r\nCount=1\r\n0=a");
        let next = with_roots(&tweaked, &[("Samples".into(), PathBuf::from("b")), ("X".into(), PathBuf::from("c"))]).unwrap();
        assert!(next.contains("Zoom=4") && next.contains("[Folders]\r\nCount=1\r\n0=a"));
        assert!(next.contains("[DataFolders]\r\nCount=2\r\n") && next.contains("NodePath_1=c\r\n"));
        assert!(!next.contains("NodePath_0=a"));
        assert_eq!(with_roots(&next, &[("Samples".into(), PathBuf::from("b")), ("X".into(), PathBuf::from("c"))]).unwrap(), next);
    }

    #[test]
    fn cloud_roots_only_link_existing_paths() {
        let save = std::env::temp_dir().join(format!("lb-fl-{}", std::process::id()));
        let library = save.join("share");
        fs::create_dir_all(&library).unwrap();
        let config = Config { server_url: "http://x".into(), library_dir: Some(library.clone()), save_dir: save.clone() };
        let mirror = mirror_dir(&config);
        fs::create_dir_all(&mirror).unwrap();
        fs::write(mirror.join(EXTRAS), "\u{feff}Serveur=\\\\hote\\partage\r\n\r\n").unwrap();
        let list = roots(&config);
        assert_eq!(list, [("Samples du serveur".into(), library), ("Serveur".into(), PathBuf::from(r"\\hote\partage"))]);
        assert!(!mirror.join("Samples").exists());
        fs::remove_dir_all(save).unwrap();
    }
}
