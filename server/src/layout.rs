//! Où commence un pack dans une arborescence : le dossier qui tient ses sons ou ses rubriques
//! (Drums, Loops, FX…). Au-dessus, les dossiers de genre ou fourre-tout ne font que rassembler.

use crate::meta;
use crate::unpack::{bare, is_archive, is_part};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Noms qui, sans citer de genre, ne désignent qu'un fourre-tout.
const DUMPS: [&str; 5] = ["pack", "samplepack", "download", "downloads", "telechargements"];

#[derive(Default)]
struct Folder {
    sounds: bool,
    /// Un RAR en plusieurs volumes ne compte qu'une fois.
    archives: BTreeSet<String>,
    folders: BTreeMap<String, Folder>,
}

fn tree<'a>(files: impl Iterator<Item = &'a str>) -> Folder {
    let mut root = Folder::default();
    for file in files {
        let mut at = &mut root;
        let mut parts = file.split('/').filter(|p| !p.is_empty()).peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_some() {
                at = at.folders.entry(part.to_string()).or_default();
            } else if is_archive(Path::new(part)) {
                at.archives.insert(volume(part));
            } else {
                at.sounds = true;
            }
        }
    }
    root
}

fn volume(name: &str) -> String {
    let name = name.to_lowercase();
    match name.strip_suffix(".rar").and_then(|s| s.rsplit_once(".part")) {
        Some((stem, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => format!("{stem}.rar"),
        _ => name,
    }
}

fn gathering(name: &str) -> bool {
    meta::is_group_name(name) || DUMPS.contains(&bare(name).as_str())
}

fn has_parts(folder: &Folder) -> bool {
    folder.folders.keys().any(|n| n.chars().any(char::is_alphabetic) && is_part(n))
}

/// Sous-dossier qui n'est qu'une partie de son parent.
fn rubric(name: &str, parent: &str) -> bool {
    if is_part(name) {
        return true;
    }
    // Sous un genre, un nom numéroté ou au même genre reste celui d'un pack.
    if gathering(parent) {
        return false;
    }
    let own = meta::own_words(parent);
    if meta::own_words(name).iter().any(|w| own.contains(w)) {
        return true;
    }
    // « 01 - Midnight », « Sunset 128 BPM » : les morceaux d'un même pack.
    let lower = name.to_lowercase();
    let mut words = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).peekable();
    words.peek().is_some_and(|w| w.len() <= 2 && w.chars().all(|c| c.is_ascii_digit()))
        || words.any(|w| w.ends_with("bpm") || w.parse::<u32>().is_ok_and(|n| (60..=200).contains(&n)))
}

/// Rien si ce dossier est un pack ; sinon, s'il rassemble des packs à coup sûr.
fn verdict(name: &str, folder: &Folder) -> Option<bool> {
    let total = folder.folders.len() + folder.archives.len();
    let alone = !folder.sounds && folder.archives.is_empty() && folder.folders.len() == 1;
    let (mut rubrics, mut gatherers, mut built) = (0, false, false);
    for (child, inner) in &folder.folders {
        let gathers = verdict(child, inner) == Some(true);
        // Un seul dossier, qui tient lui-même des rubriques : le pack, c'est lui.
        if alone && !is_part(child) && (gathers || has_parts(inner)) {
            return Some(true);
        }
        if gathers {
            gatherers = true;
        } else if rubric(child, name) {
            rubrics += 1;
        } else {
            built |= has_parts(inner);
        }
    }
    if rubrics * 2 >= total {
        return None;
    }
    if gatherers {
        return Some(true);
    }
    if folder.sounds {
        return built.then_some(false);
    }
    if gathering(name) || folder.folders.is_empty() && total > 1 {
        return Some(true);
    }
    // Des sous-dossiers qui n'ont que des sons sont les catégories d'un pack, quels que soient leurs noms.
    built.then_some(false)
}

/// Les dossiers qui rassemblent des packs, par chemin, et si c'est sûr.
pub fn boxes<'a>(files: impl Iterator<Item = &'a str>) -> Vec<(String, bool)> {
    fn walk(folder: &Folder, at: &str, out: &mut Vec<(String, bool)>) {
        for (name, inner) in &folder.folders {
            if let Some(sure) = verdict(name, inner) {
                let path = format!("{at}{name}");
                walk(inner, &format!("{path}/"), out);
                out.push((path, sure));
            }
        }
    }
    let mut out = Vec::new();
    walk(&tree(files), "", &mut out);
    out
}

#[derive(Debug)]
pub struct Root {
    /// Chemin dans le dossier examiné.
    pub path: String,
    pub sure: bool,
    /// Genre cité par un des dossiers traversés, le plus proche d'abord.
    pub genre: Option<&'static str>,
}

impl Root {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// Les packs que rassemble le dossier `name`, aussi profond qu'ils soient ; rien s'il en est un
/// lui-même. `strict` : ne traverser que les dossiers dont on est sûr.
pub fn roots<'a>(name: &str, files: impl Iterator<Item = &'a str>, strict: bool) -> Vec<Root> {
    fn walk(name: &str, folder: &Folder, at: &str, above: (bool, Option<&'static str>), strict: bool, out: &mut Vec<Root>) -> bool {
        let Some(sure) = verdict(name, folder).filter(|sure| *sure || !strict) else { return false };
        let below = (above.0 && sure, meta::named_genre(name).or(above.1));
        for (child, inner) in &folder.folders {
            let path = format!("{at}{child}");
            if !walk(child, inner, &format!("{path}/"), below, strict, out) {
                out.push(Root { path, sure: below.0, genre: below.1 });
            }
        }
        true
    }
    let mut out = Vec::new();
    walk(name, &tree(files), "", (true, None), strict, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::{boxes, roots};

    fn found(name: &str, files: &[&str]) -> Vec<(String, bool)> {
        roots(name, files.iter().copied(), false).into_iter().map(|r| (r.path, r.sure)).collect()
    }

    #[test]
    fn a_pack_starts_where_its_parts_are() {
        let deep = ["Bass House/_RGD_BASS_HOUSE_ESSENTIALS_VX/Drums/Kicks/a.wav", "Bass House/_RGD_BASS_HOUSE_ESSENTIALS_VX/Loops/b.wav",
            "Bass House/_RGD_BASS_HOUSE_ESSENTIALS_VX/FX/c.wav", "Bass House/_RGD_BASS_HOUSE_ESSENTIALS_VX/One Shots/d.wav"];
        let pack = "Bass House/_RGD_BASS_HOUSE_ESSENTIALS_VX".to_string();
        assert_eq!(found("Pack", &deep), [(pack.clone(), true)]);
        assert_eq!(roots("Pack", deep.iter().copied(), true)[0].genre, Some("Bass House"));
        assert_eq!(boxes(deep.iter().map(|f| *f)), [("Bass House".to_string(), true)]);
        assert_eq!(found("_RGD_BASS_HOUSE_ESSENTIALS_VX", &["Drums/a.wav", "Loops/b.wav", "RGD Specials/c.wav"]), []);
        // Genre sans rubrique en dessous, plusieurs genres, pack à plat.
        assert_eq!(found("Pack", &["Bass House/_RGD/a.wav"]), [("Bass House/_RGD".to_string(), true)]);
        assert_eq!(found("Mes sons", &["Trap/Neon/Drums/a.wav", "Drill/Dusk/Loops/b.wav"]), [("Drill/Dusk".to_string(), true), ("Trap/Neon".to_string(), true)]);
        assert_eq!(found("Bass House", &["Drums/a.wav", "Loops/b.wav"]), []);
        assert_eq!(found("Neon Kit", &["Drum Hits/a.wav", "Top Loops/b.wav", "Construction Kits/Kit 1/Drums/c.wav"]), []);
        assert_eq!(found("Neon Kit", &["01 Midnight/Drums/a.wav", "Sunset 128 BPM/Bass/b.wav"]), []);
        assert_eq!(found("Neon", &["Midnight/Drums/a.wav", "Sunset/Bass/b.wav"]), [("Midnight".to_string(), false), ("Sunset".to_string(), false)]);
    }

    #[test]
    fn compilations_are_told_from_packs() {
        let sure = |path: &str| (path.to_string(), true);
        assert_eq!(found("Trap", &["Neon/a.wav", "Dusk/b.wav"]), [sure("Dusk"), sure("Neon")]);
        assert_eq!(found("Trap", &["Neon/a.wav"]), [sure("Neon")]);
        assert_eq!(found("Downloads", &["a.zip", "Neon/a.wav"]), [sure("Neon")]);
        assert_eq!(found("Stuff", &["Neon/Drums/a.wav", "Dusk/Loops/b.wav"]), [("Dusk".to_string(), false), ("Neon".to_string(), false)]);
        assert_eq!(found("OPS - Hardstyle Fills (Vol. 1)", &["Acid Fills/a.wav", "Fills (1 bar)/b.wav", "Fills (2 beats)/c.wav", "Tom Fills/d.wav"]), []);
        assert_eq!(found("OPS - Hardstyle Buildups (Vol. 1)", &["Build Up 01/a.wav", "Build Up 02/b.wav", "Full Buildups/c.wav"]), []);
        assert_eq!(found("OPS - Kick Builder (CR1)", &["Crunches/Crunches (Normal)/a.wav", "Punches/Punches (Raw)/b.wav", "Attacks/Attacks (Clicks)/c.wav"]), []);
        assert_eq!(found("Neon Drums", &["Kicks/a.wav", "Snares/b.wav"]), []);
        assert_eq!(found("Trap", &["a.wav", "Neon/b.wav"]), []);
        assert_eq!(found("My Pack", &["Cool Stuff/a.wav"]), []);
    }
}
