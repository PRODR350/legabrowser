//! Décompression des ZIP et RAR importés : les packs sont ouverts proprement, les projets FL zippés restent entiers.

use crate::auth::random_token;
use crate::packs::{clean_path, unique, MAX_ENTRIES};
use crate::{covers, formats, scan};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Niveaux d'archives rangées dans d'autres archives qui sont ouvertes.
const DEPTH: u32 = 8;

/// Un nom réduit à ses lettres et chiffres, pour reconnaître le même sous deux écritures.
pub fn bare(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Dossier qui ne fait que répéter le nom de l'archive ou du pack.
fn redundant(folder: &str, names: &[&str]) -> bool {
    let folder = bare(folder);
    names.iter().map(|n| bare(n)).any(|n| {
        !n.is_empty() && (folder == n || (folder.len().min(n.len()) >= 4 && (folder.starts_with(&n) || n.starts_with(&folder))))
    })
}

/// Mots qui désignent une rubrique d'un pack, pas un pack.
pub const PARTS: &str = "audio wav wavs aiff mp mid midi preset presets sample samples sound sounds one shot shots oneshot oneshots \
loop loops drum drums kick kicks snare snares clap claps hat hats hihat hihats perc percs percussion bass basses synth synths \
lead leads pad pads pluck plucks fx effect effects sfx vocal vocals vox fill fills melody melodies chord chords demo demos \
track tracks project projects flp stem stems instrument instruments song starter starters construction kit kits serum bank banks \
content files extras bonus data pack packs elements and hit hits top tops tom toms cymbal cymbals crash crashes ride rides \
shaker shakers riser risers impact impacts texture textures foley guitar guitars piano pianos keys sub subs acapella acapellas \
hook hooks phrase phrases transition transitions uplifter uplifters downlifter downlifters sweep sweeps noise atmos atmosphere \
atmospheres stab stabs arp arps pattern patterns break breaks wet dry bpm";

pub fn is_part(name: &str) -> bool {
    name.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).all(|w| PARTS.split(' ').any(|p| p.eq_ignore_ascii_case(w)))
}

/// Le dossier qui contient toute l'archive, quand il porte le nom d'un pack et non d'une rubrique.
fn pack_root(source: &Path) -> Option<String> {
    let mut root: Option<String> = None;
    for rel in entries(source).ok()?.iter().filter_map(|n| n.as_deref().and_then(clean_path)) {
        if !scan::is_indexed(&rel) && !covers::is_image(&rel) {
            continue;
        }
        let mut parts = rel.iter();
        let first = parts.next()?.to_string_lossy().into_owned();
        parts.next()?;
        if root.as_ref().is_some_and(|r| *r != first) {
            return None;
        }
        root = Some(first);
    }
    root.filter(|r| !is_part(r))
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Archive que le serveur sait ouvrir.
pub fn is_archive(path: &Path) -> bool {
    has_ext(path, "zip") || has_ext(path, "rar")
}

/// Suite d'un RAR en plusieurs volumes : elle se lit avec le premier, s'il est là.
pub fn is_following_volume(path: &Path) -> bool {
    if !has_ext(path, "rar") {
        return false;
    }
    let archive = unrar::Archive::new(path);
    let first = archive.first_part();
    archive.is_multipart() && first != path && first.is_file()
}

/// Nom sans extension, ni numéro de volume.
fn stem(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    match stem.rsplit_once(".part") {
        Some((name, n)) if has_ext(path, "rar") && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => name.to_string(),
        _ => stem,
    }
}

/// FL n'ouvre comme projet que les ZIP.
fn is_loop_package(path: &Path) -> anyhow::Result<bool> {
    if !has_ext(path, "zip") {
        return Ok(false);
    }
    let archive = zip::ZipArchive::new(File::open(path)?)?;
    let names: Vec<&str> = archive.file_names().collect();
    Ok(formats::loop_package(&names).is_some())
}

/// ZIP ou RAR d'un seul tenant qui contient un projet FL, où qu'il soit rangé.
pub fn holds_project(source: &Path) -> bool {
    if !is_archive(source) || has_ext(source, "rar") && unrar::Archive::new(source).is_multipart() {
        return false;
    }
    entries(source).is_ok_and(|names| {
        names.iter().flatten().filter_map(|n| clean_path(n)).any(|p| formats::kept(&p) && has_ext(&p, "flp"))
    })
}

/// Projet d'un autre logiciel emballé dans un ZIP ou un RAR d'un seul tenant.
pub fn foreign_project(source: &Path) -> Option<String> {
    if !is_archive(source) || has_ext(source, "rar") && unrar::Archive::new(source).is_multipart() {
        return None;
    }
    let names = entries(source).ok()?;
    let names: Vec<&str> = names.iter().flatten().map(String::as_str).collect();
    let found = formats::foreign_package(&names)?;
    found.rsplit(['/', '\\']).next().map(str::to_string)
}

pub struct Unpacker<'a> {
    /// Octets décompressés encore permis, tous ZIP confondus.
    pub budget: u64,
    pub entries: usize,
    /// Dossier de travail, hors du pack.
    pub work: &'a Path,
    /// Envoi de projets : toute archive qui contient un FLP reste entière.
    pub projects: bool,
}

impl Unpacker<'_> {
    fn stays_whole(&self, source: &Path) -> anyhow::Result<bool> {
        Ok(is_loop_package(source)? || self.projects && holds_project(source))
    }

    /// Importe `source`, reçue sous le nom `rel`, dans `files`. `alone` : elle constitue tout le pack.
    /// Rend alors le nom de son dossier racine, quand il dit autre chose que celui de l'archive.
    pub fn import(&mut self, source: &Path, rel: &Path, pack: &str, alone: bool, files: &Path) -> anyhow::Result<Option<String>> {
        if self.stays_whole(source)? {
            let target = unique(files.join(rel));
            std::fs::create_dir_all(target.parent().unwrap())?;
            std::fs::rename(source, target)?;
            return Ok(None);
        }
        let stem = stem(rel);
        let dest = if alone { files.to_path_buf() } else { files.join(rel.parent().unwrap_or(Path::new(""))).join(&stem) };
        // « Constructeur - Pack » : le dossier racine ne reprend souvent que le titre.
        let title = pack.split_once(" - ").map_or(pack, |x| x.1);
        let root = alone.then(|| pack_root(source)).flatten().filter(|r| !redundant(r, &[&stem, pack, title]));
        let mut names = vec![stem.as_str(), pack, title];
        names.extend(root.as_deref());
        self.extract(source, &dest, &names, 0)?;
        Ok(root)
    }

    /// Décompresse ce qui est reconnu et dit combien de fichiers.
    fn extract(&mut self, source: &Path, dest: &Path, names: &[&str], depth: u32) -> anyhow::Result<usize> {
        let entries = entries(source)?;
        let mut kept: HashMap<usize, Vec<PathBuf>> = HashMap::new();
        for (i, name) in entries.iter().enumerate() {
            let Some(rel) = name.as_deref().and_then(clean_path) else { continue };
            if formats::kept(&rel) {
                kept.insert(i, rel.iter().map(PathBuf::from).collect());
            }
        }
        // Seuls les sons et les images disent quel dossier n'est qu'une enveloppe.
        let leading: Vec<&Vec<PathBuf>> = kept
            .values()
            .filter(|k| k.last().is_some_and(|f| scan::is_indexed(f) || covers::is_image(f)))
            .collect();
        let mut skip = 0;
        while let Some(first) = leading.first().and_then(|k| k.get(skip)) {
            if !redundant(&first.to_string_lossy(), names) || !leading.iter().all(|k| k.len() > skip + 1 && k[skip] == *first) {
                break;
            }
            skip += 1;
        }
        let wrapper: Vec<PathBuf> = leading.first().map_or_else(Vec::new, |k| k[..skip].to_vec());
        for parts in kept.values_mut() {
            if parts.len() > skip && parts.starts_with(&wrapper) {
                parts.drain(..skip);
            }
        }
        let mut written = Vec::new();
        if has_ext(source, "rar") {
            let mut archive = unrar::Archive::new(source).open_for_processing()?;
            let mut i = 0;
            while let Some(header) = archive.read_header()? {
                if header.entry().is_split_before() {
                    archive = header.skip()?;
                    continue;
                }
                archive = match kept.get(&i) {
                    Some(parts) => {
                        self.spend(header.entry().unpacked_size)?;
                        let target = self.reserve(dest, &parts[..])?;
                        let next = header.extract_to(&target)?;
                        // Un lien symbolique pourrait désigner un fichier hors du pack.
                        if std::fs::symlink_metadata(&target).is_ok_and(|m| m.is_file()) {
                            written.push(target);
                        } else {
                            let _ = std::fs::remove_file(&target);
                        }
                        next
                    }
                    None => header.skip()?,
                };
                i += 1;
            }
        } else {
            let mut archive = zip::ZipArchive::new(File::open(source)?)?;
            for i in 0..entries.len() {
                let Some(parts) = kept.get(&i) else { continue };
                let mut entry = archive.by_index(i)?;
                let target = self.reserve(dest, &parts[..])?;
                let size = std::io::copy(&mut (&mut entry).take(self.budget + 1), &mut File::create(&target)?)?;
                self.spend(size)?;
                written.push(target);
            }
        }
        if depth < DEPTH {
            for inner in written.iter().filter(|p| is_archive(p) && !is_following_volume(p)) {
                self.open_nested(inner, depth + 1);
            }
        }
        Ok(written.iter().filter(|f| scan::is_indexed(f) || covers::is_image(f)).count())
    }

    fn reserve(&mut self, dest: &Path, parts: &[PathBuf]) -> anyhow::Result<PathBuf> {
        self.entries += 1;
        anyhow::ensure!(self.entries <= MAX_ENTRIES, "trop de fichiers");
        let target = unique(dest.join(parts.iter().collect::<PathBuf>()));
        std::fs::create_dir_all(target.parent().unwrap())?;
        Ok(target)
    }

    fn spend(&mut self, size: u64) -> anyhow::Result<()> {
        anyhow::ensure!(size <= self.budget, "archive trop volumineuse une fois décompressée");
        self.budget -= size;
        Ok(())
    }

    /// Une archive rangée dans un pack s'ouvre à côté d'elle-même ; au moindre doute elle reste telle quelle.
    fn open_nested(&mut self, source: &Path, depth: u32) {
        if self.stays_whole(source).unwrap_or(true) {
            return;
        }
        let stem = stem(source);
        let temp = self.work.join(random_token());
        if self.extract(source, &temp, &[&stem], depth).is_ok_and(|n| n > 0)
            && std::fs::rename(&temp, unique(source.with_file_name(&stem))).is_ok()
        {
            let _ = std::fs::remove_file(source);
        }
    }
}

/// Noms des entrées dans l'ordre de l'archive ; rien pour un dossier.
fn entries(source: &Path) -> anyhow::Result<Vec<Option<String>>> {
    let mut out = Vec::new();
    if has_ext(source, "rar") {
        let mut archive = unrar::Archive::new(source).open_for_processing()?;
        while let Some(header) = archive.read_header()? {
            let entry = header.entry();
            // La suite d'un fichier coupé entre deux volumes n'est pas une entrée de plus.
            if entry.is_split_before() {
                archive = header.skip()?;
                continue;
            }
            out.push(entry.is_file().then(|| entry.filename.to_string_lossy().into_owned()));
            anyhow::ensure!(out.len() <= MAX_ENTRIES, "archive trop grande");
            archive = header.skip()?;
        }
    } else {
        let mut archive = zip::ZipArchive::new(File::open(source)?)?;
        anyhow::ensure!(archive.len() <= MAX_ENTRIES, "archive trop grande");
        for i in 0..archive.len() {
            let entry = archive.by_index_raw(i)?;
            out.push(entry.is_file().then(|| entry.name().to_string()));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zipped(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn packs_open_and_loop_packages_stay_zipped() {
        let work = std::env::temp_dir().join(format!("ls-unpack-{}", random_token()));
        let files = work.join("files");
        std::fs::create_dir_all(&files).unwrap();
        let inner = work.join("inner.zip");
        zipped(&inner, &[("Snares/s.wav", b"s")]);
        let song = work.join("song.zip");
        zipped(&song, &[("Song.flp", b"p"), ("kick.wav", b"k")]);
        let pack = work.join("pack.zip");
        zipped(
            &pack,
            &[
                ("Neon Kit WAV/Kicks/k.wav", b"k"),
                ("Neon Kit WAV/Demo/demo.flp", b"p"),
                ("Neon Kit WAV/Snares.zip", &std::fs::read(&inner).unwrap()),
                ("Neon Kit WAV/Beat.zip", &std::fs::read(&song).unwrap()),
                ("__MACOSX/Neon Kit WAV/._k.wav", b"x"),
            ],
        );
        let mut unpacker = Unpacker { budget: 1 << 20, entries: 0, work: &work, projects: false };
        unpacker.import(&pack, Path::new("Neon_Kit.zip"), "Neon Kit", true, &files).unwrap();
        for expected in ["Kicks/k.wav", "Demo/demo.flp", "Snares/s.wav", "Beat.zip"] {
            assert!(files.join(expected).is_file(), "{expected}");
        }
        assert!(!files.join("Snares.zip").exists());

        unpacker.import(&song, Path::new("My Song.zip"), "My Song", true, &files).unwrap();
        assert!(files.join("My Song.zip").is_file());
        assert!(!files.join("Song.flp").exists());
        std::fs::remove_dir_all(work).unwrap();
    }

    #[test]
    fn project_zips_are_never_extracted() {
        let work = std::env::temp_dir().join(format!("ls-unpack-{}", random_token()));
        let files = work.join("files");
        std::fs::create_dir_all(&files).unwrap();
        let versions = work.join("versions.zip");
        zipped(&versions, &[("Beat/Beat.flp", b"1"), ("Beat/Beat 2.flp", b"2"), ("Beat/kick.wav", b"k")]);
        let deep = work.join("deep.zip");
        zipped(&deep, &[("Rendu/mix.wav", b"m"), ("Source/FL/Song.flp", b"p")]);
        let lot = work.join("lot.zip");
        zipped(&lot, &[("Lot/Deep.zip", &std::fs::read(&deep).unwrap()), ("Lot/Notes/a.txt", b"a")]);

        let mut unpacker = Unpacker { budget: 1 << 20, entries: 0, work: &work, projects: false };
        unpacker.import(&versions, Path::new("Beat.zip"), "Beat", true, &files).unwrap();
        assert!(files.join("Beat.zip").is_file() && !files.join("Beat.flp").exists());

        unpacker.projects = true;
        unpacker.import(&lot, Path::new("Lot.zip"), "Lot", true, &files).unwrap();
        assert!(files.join("Deep.zip").is_file() && !files.join("Deep").exists());
        unpacker.import(&deep, Path::new("Song.zip"), "Song", true, &files).unwrap();
        assert!(files.join("Song.zip").is_file() && !files.join("Source").exists());
        std::fs::remove_dir_all(work).unwrap();
    }

    #[test]
    fn archives_nested_several_levels_deep_are_all_opened() {
        let work = std::env::temp_dir().join(format!("ls-unpack-{}", random_token()));
        let files = work.join("files");
        std::fs::create_dir_all(&files).unwrap();
        let pack = work.join("pack.zip");
        zipped(&pack, &[("Level 5/s5.wav", b"5")]);
        for level in (1..5).rev() {
            let inner = std::fs::read(&pack).unwrap();
            zipped(&pack, &[(&format!("s{level}.wav"), b"s"), (&format!("Level {}.zip", level + 1), &inner)]);
        }
        let mut unpacker = Unpacker { budget: 1 << 20, entries: 0, work: &work, projects: false };
        unpacker.import(&pack, Path::new("Pack.zip"), "Pack", true, &files).unwrap();
        assert!(files.join("Level 2/Level 3/Level 4/Level 5/s5.wav").is_file());
        std::fs::remove_dir_all(work).unwrap();
    }

    #[test]
    fn root_folder_repeating_the_title_is_dropped() {
        let work = std::env::temp_dir().join(format!("ls-unpack-{}", random_token()));
        let files = work.join("files");
        std::fs::create_dir_all(&files).unwrap();
        let pack = work.join("pack.zip");
        zipped(&pack, &[("Neon Kit/Kicks/k.wav", b"k")]);
        let mut unpacker = Unpacker { budget: 1 << 20, entries: 0, work: &work, projects: false };
        let root = unpacker.import(&pack, Path::new("vnd_77.zip"), "Maker - Neon Kit", true, &files).unwrap();
        assert!(root.is_none() && files.join("Kicks/k.wav").is_file());
        std::fs::remove_dir_all(work).unwrap();
    }

    #[test]
    fn the_root_folder_of_an_archive_names_the_pack() {
        let work = std::env::temp_dir().join(format!("ls-unpack-{}", random_token()));
        for (root, named) in [("KSHMR-Vol.3", true), ("Drum Samples", false)] {
            let files = work.join(root).join("files");
            std::fs::create_dir_all(&files).unwrap();
            let pack = work.join(root).join("pack.zip");
            zipped(&pack, &[(&format!("{root}/KSHMR_Drums/k.wav"), b"k"), (&format!("{root}/KSHMR_Fills/f.wav"), b"f")]);
            let mut unpacker = Unpacker { budget: 1 << 20, entries: 0, work: &work, projects: false };
            let found = unpacker.import(&pack, Path::new("download_77.zip"), "download 77", true, &files).unwrap();
            assert_eq!(found.as_deref(), named.then_some(root));
            let inside = if named { files.clone() } else { files.join(root) };
            assert!(inside.join("KSHMR_Drums/k.wav").is_file(), "{root}");
        }
        std::fs::remove_dir_all(work).unwrap();
    }
}
