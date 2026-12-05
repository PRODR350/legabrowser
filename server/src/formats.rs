//! Formats pris en charge hors audio : familles, détection du plugin et lecture des en-têtes.

use crate::meta;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const PRESET_EXT: &[&str] = &[
    "fxp", "fxb", "vstpreset", "fst", "aupreset", "vital", "vitalbank", "vitaltable", "serumpreset",
    "nmsv", "nksf", "nksfx", "nki", "nkm", "nkb", "ens", "ism", "nrkt", "ksd", "nfm8", "h2p", "h4p",
    "syx", "sf2", "sf3", "sfz", "dspreset", "dslibrary", "exs", "adg", "adv", "ffp", "vpreset", "spf",
    "spf2", "sbf", "phaseplant", "phasebank", "multipass", "pgtx", "prt_omn", "mlt_omn", "bwpreset",
    "mxsnd", "mxgrp", "mxfx", "repatch", "pst", "helm", "nxp", "preset", "wt", "gig", "xpm", "xpn",
    "xtd", "akp", "pgm", "kmp", "amxd", "rx2", "rex", "mxp", "tfx", "prst", "vitallfo",
];
const MIDI_EXT: &[&str] = &[
    "mid", "midi", "rmi", "kar", "fsc", "musicxml", "mxl", "mscz", "mscx", "gp", "gp3", "gp4", "gp5",
    "gpx", "sib", "dorico", "abc",
];
const PROJECT_EXT: &[&str] = &["flp", "als", "alc", "alp", "cpr", "rpp", "ptx", "song", "bwproject", "rns", "reason", "mxprj"];
const ARCHIVE_EXT: &[&str] = &["zip", "rar", "7z"];

/// Extensions dont le plugin ne fait aucun doute.
const BY_EXT: &[(&str, &str)] = &[
    ("vital", "Vital"), ("vitalbank", "Vital"), ("vitaltable", "Vital"), ("serumpreset", "Serum 2"),
    ("nmsv", "Massive"), ("nki", "Kontakt"), ("nkm", "Kontakt"), ("nkb", "Kontakt"), ("ens", "Reaktor"),
    ("ism", "Reaktor"), ("nrkt", "Reaktor"), ("nfm8", "FM8"), ("syx", "SysEx"), ("sf2", "SoundFont"),
    ("sf3", "SoundFont"), ("sfz", "SFZ"), ("dspreset", "Decent Sampler"), ("dslibrary", "Decent Sampler"),
    ("exs", "EXS24"), ("adg", "Ableton"), ("adv", "Ableton"), ("ffp", "FabFilter"), ("vpreset", "Valhalla"),
    ("spf", "Spire"), ("spf2", "Spire"), ("sbf", "Spire"), ("phaseplant", "Phase Plant"),
    ("phasebank", "Phase Plant"), ("multipass", "Multipass"), ("pgtx", "Pigments"),
    ("prt_omn", "Omnisphere"), ("mlt_omn", "Omnisphere"), ("bwpreset", "Bitwig"), ("mxsnd", "Maschine"),
    ("mxgrp", "Maschine"), ("mxfx", "Maschine"), ("repatch", "Reason"), ("helm", "Helm"), ("nxp", "Nexus"),
    ("xpm", "MPC"), ("xpn", "MPC"), ("amxd", "Max for Live"), ("gig", "GigaStudio"), ("rx2", "ReCycle"),
    ("rex", "ReCycle"), ("vitallfo", "Vital"),
];

/// Jamais gardés : programmes, installeurs, scripts et raccourcis qu'un pack partagé ferait lancer.
const REFUSED_EXT: &str = "exe msi msix msp dll com scr pif bat cmd ps1 psm1 vbs vbe js jse wsf wsh hta cpl jar \
lnk reg inf sys drv ocx apk app dmg pkg mpkg deb rpm sh command so dylib vst vst3 component aaxplugin clap iso img \
msc scf url library-ms search-ms chm";
const BUNDLE_EXT: &str = "app vst vst3 component aaxplugin clap pkg mpkg";

/// Un fichier à garder avec son pack, qu'il soit listé ou non (notes, échantillons Kontakt…).
pub fn kept(path: &Path) -> bool {
    let mut parts = path.iter().map(|p| p.to_string_lossy()).peekable();
    while let Some(part) = parts.next() {
        let last = parts.peek().is_none();
        // Un plugin macOS est un dossier : son extension le trahit aussi.
        let list = if last { REFUSED_EXT } else { BUNDLE_EXT };
        let refused = part.rsplit_once('.').is_some_and(|(_, ext)| list.split_whitespace().any(|r| r.eq_ignore_ascii_case(ext)));
        let junk = part.starts_with('.') || crate::packs::is_mac_junk(&part)
            || last && ["thumbs.db", "ehthumbs.db", "desktop.ini"].iter().any(|n| n.eq_ignore_ascii_case(&part));
        if refused || junk {
            return false;
        }
    }
    path.file_name().is_some()
}

/// Noms cherchés dans les dossiers quand le format est commun à plusieurs plugins.
const KNOWN: &[(&str, &str)] = &[
    ("serum 2", "Serum 2"), ("serum2", "Serum 2"), ("serum", "Serum"), ("vital", "Vital"),
    ("sylenth1", "Sylenth1"), ("sylenth", "Sylenth1"), ("massive x", "Massive X"), ("massive", "Massive"),
    ("spire", "Spire"), ("nexus", "Nexus"), ("omnisphere", "Omnisphere"), ("diva", "Diva"),
    ("zebra", "Zebra"), ("zebra2", "Zebra"), ("hive", "Hive"), ("repro", "Repro"), ("pigments", "Pigments"),
    ("analog lab", "Analog Lab"), ("phase plant", "Phase Plant"), ("kontakt", "Kontakt"),
    ("reaktor", "Reaktor"), ("fm8", "FM8"), ("avenger", "Avenger"), ("dune", "Dune"), ("surge", "Surge"),
    ("harmor", "Harmor"), ("sytrus", "Sytrus"), ("purity", "Purity"), ("electrax", "ElectraX"),
    ("portal", "Portal"), ("shaperbox", "ShaperBox"), ("kick 3", "Kick 3"), ("kick3", "Kick 3"),
];

const MAX_READ: u64 = 64 * 1024 * 1024;
const MAX_LISTED: usize = 500;

pub fn family(ext: &str) -> Option<&'static str> {
    let ext = ext.to_ascii_lowercase();
    [
        ("audio", &meta::AUDIO_EXT[..]),
        ("preset", PRESET_EXT),
        ("midi", MIDI_EXT),
        ("project", PROJECT_EXT),
        ("archive", ARCHIVE_EXT),
    ]
    .into_iter()
    .find(|(_, list)| list.contains(&ext.as_str()))
    .map(|(name, _)| name)
}

#[derive(Default)]
pub struct Info {
    pub bpm: Option<f64>,
    pub key: Option<(u8, bool)>,
    pub duration: Option<f64>,
    pub plugins: Vec<String>,
    pub detail: String,
    /// Auteur inscrit dans un projet.
    pub artist: String,
    /// Archive qui est en réalité un projet à ouvrir tel quel.
    pub project: bool,
}

fn by_ext(ext: &str) -> Option<&'static str> {
    BY_EXT.iter().find(|x| x.0 == ext).map(|x| x.1)
}

/// FL nomme les VST d'après leur fichier : ramener les variantes à un seul nom.
fn canonical(name: &mut String) {
    let bare = name.trim_end_matches("_x64").trim_end_matches(" (x64)").trim_end_matches(" x64");
    *name = match bare.to_lowercase().as_str() {
        "serum2" => "Serum 2".into(),
        "serum" => "Serum".into(),
        "sylenth1" => "Sylenth1".into(),
        _ => bare.to_string(),
    };
}

fn plugin_in(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let joined = format!(" {} ", words.join(" "));
    KNOWN.iter().find(|(k, _)| joined.contains(&format!(" {k} "))).map(|x| x.1)
}

/// Plugin d'un preset d'après son extension, sinon ses dossiers (du plus proche au plus lointain).
pub fn plugin_from_path(rel: &str, ext: &str) -> Option<&'static str> {
    if let Some(p) = by_ext(ext) {
        return Some(p);
    }
    if !["fxp", "fxb", "vstpreset", "h2p", "aupreset", "pst", "nksf", "nksfx", "ksd", "preset"].contains(&ext) {
        return None;
    }
    let mut parts = rel.split('/').rev();
    let file = parts.next().unwrap_or("");
    parts
        .find_map(plugin_in)
        .or_else(|| plugin_in(file.rsplit_once('.').map_or(file, |x| x.0)))
}

fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    File::open(path)?.take(limit).read_to_end(&mut out)?;
    Ok(out)
}

/// Lit ce que le fichier dit de lui-même ; un contenu inattendu donne simplement moins d'informations.
pub fn inspect(path: &Path, rel: &str, ext: &str) -> io::Result<Info> {
    let mut info = match ext {
        "mid" | "midi" | "rmi" | "kar" => midi(&read(path, MAX_READ)?),
        "flp" | "fst" | "fsc" => fl(&read(path, MAX_READ)?, ext),
        "fxp" | "fxb" => fxp(&read(path, 64)?),
        "vstpreset" => vstpreset(&read(path, MAX_READ)?),
        "nksf" | "nksfx" => nks(&read(path, 1 << 20)?),
        "zip" => archive(path)?,
        _ => {
            File::open(path)?;
            Info::default()
        }
    };
    if family(ext) == Some("preset") && info.plugins.is_empty() {
        let plugin = match plugin_from_path(rel, ext) {
            Some(p) => Some(p.to_string()),
            None => match ext {
                "fxp" | "fxb" => fxp_id(&read(path, 64)?).map(|id| format!("VST2 {id}")),
                "vstpreset" => Some("VST3".into()),
                "h2p" | "h4p" => Some("u-he".into()),
                "aupreset" => Some("Audio Unit".into()),
                "nksf" | "nksfx" => Some("NKS".into()),
                "ksd" => Some("Native Instruments".into()),
                "pst" => Some("Logic".into()),
                _ => None,
            },
        };
        info.plugins.extend(plugin);
    }
    for p in &mut info.plugins {
        canonical(p);
    }
    let mut seen = std::collections::HashSet::new();
    info.plugins.retain(|p| seen.insert(p.to_lowercase()));
    Ok(info)
}

fn be32(d: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(p..p + 4)?.try_into().ok()?))
}

fn le32(d: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?))
}

fn ascii(d: &[u8]) -> String {
    let end = d.iter().position(|b| *b == 0).unwrap_or(d.len());
    String::from_utf8_lossy(&d[..end]).trim().to_string()
}

/* ---------- VST ---------- */

fn fxp_id(d: &[u8]) -> Option<String> {
    let id = d.get(16..20).filter(|_| d.starts_with(b"CcnK"))?;
    id.iter().all(u8::is_ascii_graphic).then(|| ascii(id))
}

fn fxp(d: &[u8]) -> Info {
    let mut info = Info::default();
    if !d.starts_with(b"CcnK") {
        return info;
    }
    match fxp_id(d).as_deref() {
        Some("XfsX") => info.plugins.push("Serum".into()),
        Some("syl1") => info.plugins.push("Sylenth1".into()),
        _ => {}
    }
    info.detail = match d.get(8..12) {
        Some(b"FxBk" | b"FBCh") => match be32(d, 24) {
            Some(n) if n > 0 && n < 100_000 => format!("Banque VST2 · {n} programmes"),
            _ => "Banque VST2".into(),
        },
        _ => "Preset VST2".into(),
    };
    info
}

fn find(d: &[u8], needle: &[u8]) -> Option<usize> {
    d.windows(needle.len()).position(|w| w == needle)
}

fn vstpreset(d: &[u8]) -> Info {
    let mut info = Info::default();
    if !d.starts_with(b"VST3") {
        return info;
    }
    info.detail = "Preset VST3".into();
    if let Some(at) = find(d, b"id=\"PlugInName\"") {
        let rest = &d[at..d.len().min(at + 300)];
        if let Some(v) = find(rest, b"value=\"") {
            let value = &rest[v + 7..];
            if let Some(end) = value.iter().position(|b| *b == b'"') {
                let name = ascii(&value[..end]);
                if !name.is_empty() {
                    info.plugins.push(name);
                }
            }
        }
    }
    info
}

/// Les presets NKS nomment leur plugin dans la liste MessagePack « bankchain ».
fn nks(d: &[u8]) -> Info {
    let mut info = Info { detail: "Preset NKS".into(), ..Info::default() };
    let name = find(d, b"bankchain").and_then(|at| {
        let mut p = at + 9;
        if !(0x90..=0x9f).contains(d.get(p)?) {
            return None;
        }
        p += 1;
        let (len, start) = match *d.get(p)? {
            b @ 0xa0..=0xbf => (usize::from(b & 0x1f), p + 1),
            0xd9 => (usize::from(*d.get(p + 1)?), p + 2),
            _ => return None,
        };
        d.get(start..start + len).map(ascii)
    });
    info.plugins.extend(name.filter(|n| !n.is_empty()));
    info
}

/* ---------- FL Studio : .flp, .fst, .fsc ---------- */

fn utf16(d: &[u8]) -> String {
    // Les versions anciennes écrivent les textes sur un octet.
    if d.len() < 2 || d[1] != 0 {
        return ascii(d);
    }
    let units: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
    String::from_utf16_lossy(&units).trim().to_string()
}

/// Nom d'un VST dans les données du « Fruity Wrapper » : suite de blocs (id u32, taille u64).
fn wrapper_name(d: &[u8]) -> Option<String> {
    if le32(d, 0)? < 8 {
        return None;
    }
    let mut p = 4;
    while let Some(id) = le32(d, p) {
        let size = usize::try_from(u64::from_le_bytes(d.get(p + 4..p + 12)?.try_into().ok()?)).ok()?;
        let body = d.get(p + 12..(p + 12).checked_add(size)?)?;
        if id == 54 {
            return Some(ascii(body)).filter(|n| !n.is_empty());
        }
        p += 12 + size;
    }
    None
}

fn fl(d: &[u8], ext: &str) -> Info {
    let mut info = Info::default();
    let Some(start) = le32(d, 4)
        .filter(|_| d.starts_with(b"FLhd"))
        .map(|len| 8 + len as usize)
        .filter(|p| d.get(*p..p + 4) == Some(b"FLdt"))
    else {
        return info;
    };
    let (mut vst, mut native) = (Vec::new(), Vec::new());
    let (mut wrapper, mut version, mut notes) = (false, String::new(), 0usize);
    let mut p = start + 8;
    while let Some(&id) = d.get(p) {
        p += 1;
        let len = match id {
            0..=63 => 1,
            64..=127 => 2,
            128..=191 => 4,
            _ => {
                let (mut len, mut shift) = (0usize, 0);
                while let Some(&b) = d.get(p) {
                    p += 1;
                    len |= usize::from(b & 0x7f) << shift;
                    shift += 7;
                    if b < 0x80 || shift > 28 {
                        break;
                    }
                }
                len
            }
        };
        let Some(data) = d.get(p..p.saturating_add(len)) else { break };
        p += len;
        match id {
            199 => version = ascii(data),
            207 if ext == "flp" => info.artist = utf16(data),
            156 => info.bpm = le32(data, 0).map(|v| f64::from(v) / 1000.0),
            66 if info.bpm.is_none() => info.bpm = Some(f64::from(u16::from_le_bytes([data[0], data[1]]))),
            201 => {
                let name = utf16(data);
                wrapper = name == "Fruity Wrapper";
                if !wrapper && !name.is_empty() {
                    native.push(name);
                }
            }
            213 if wrapper => {
                vst.extend(wrapper_name(data));
                wrapper = false;
            }
            224 => notes += data.len() / 24,
            _ => {}
        }
    }
    // Les VST tiers d'abord : ce sont eux qu'un collaborateur doit posséder.
    for list in [&mut vst, &mut native] {
        list.sort_by_key(|n: &String| n.to_lowercase());
        list.dedup();
    }
    vst.extend(native);
    vst.truncate(60);
    let version: Vec<&str> = version.split('.').take(2).collect();
    let studio = format!("FL Studio {}", version.join(".")).trim().to_string();
    info.bpm = info.bpm.filter(|b| ext == "flp" && (10.0..=999.0).contains(b));
    info.detail = match ext {
        "flp" => format!("Projet {studio} · {} plugin(s)", vst.len()),
        "fsc" => format!("Score FL Studio · {notes} notes"),
        _ => "Preset FL Studio".into(),
    };
    if ext == "fsc" {
        vst.clear();
    }
    info.plugins = vst;
    info
}

/* ---------- MIDI ---------- */

fn varlen(d: &[u8], p: &mut usize) -> Option<u32> {
    let mut v = 0u32;
    for _ in 0..4 {
        let b = *d.get(*p)?;
        *p += 1;
        v = (v << 7) | u32::from(b & 0x7f);
        if b < 0x80 {
            return Some(v);
        }
    }
    None
}

#[derive(Default)]
struct Song {
    tempos: Vec<(u64, u32)>,
    key: Option<(i8, bool)>,
    notes: usize,
    end: u64,
    /// Notes et changements d'instrument : (tick, statut, donnée 1, donnée 2).
    events: Vec<(u64, u8, u8, u8)>,
}

/// Parcourt une piste ; s'arrête sans erreur à la première donnée incohérente.
fn track(d: &[u8], song: &mut Song) -> Option<()> {
    let (mut p, mut tick, mut running) = (0, 0u64, 0u8);
    while p < d.len() {
        tick += u64::from(varlen(d, &mut p)?);
        song.end = song.end.max(tick);
        let mut status = *d.get(p)?;
        if status >= 0x80 {
            p += 1;
        } else {
            status = running;
        }
        match status {
            0xff => {
                let kind = *d.get(p)?;
                p += 1;
                let len = varlen(d, &mut p)? as usize;
                let body = d.get(p..p + len)?;
                p += len;
                match (kind, body) {
                    (0x51, [a, b, c]) => song.tempos.push((tick, u32::from_be_bytes([0, *a, *b, *c]))),
                    (0x59, [sharps, mode]) if song.key.is_none() => song.key = Some((*sharps as i8, *mode == 1)),
                    (0x2f, _) => break,
                    _ => {}
                }
            }
            0xf0 | 0xf7 => {
                let len = varlen(d, &mut p)? as usize;
                p += len;
            }
            0x80..=0xef => {
                running = status;
                let kind = status & 0xf0;
                let size = if matches!(kind, 0xc0 | 0xd0) { 1 } else { 2 };
                let data = d.get(p..p + size)?;
                let second = data.get(1).copied().unwrap_or(0);
                if kind == 0x90 && second > 0 {
                    song.notes += 1;
                }
                if matches!(kind, 0x80 | 0x90 | 0xc0) && song.events.len() < MAX_NOTES * 4 {
                    song.events.push((tick, status, data[0], second));
                }
                p += size;
            }
            _ => return None,
        }
    }
    Some(())
}

/// En-tête et pistes : morceau, division temporelle et nombre de pistes. None si ce n'est pas du MIDI.
fn parse_midi(d: &[u8]) -> Option<(Song, u16, usize)> {
    let d = &d[find(&d[..d.len().min(64)], b"MThd")?..];
    let header = be32(d, 4)?;
    let division = d.get(12..14).map(|b| u16::from_be_bytes([b[0], b[1]]))?;
    let mut song = Song::default();
    let (mut p, mut tracks) = (8 + header as usize, 0);
    while let (Some(tag), Some(len)) = (d.get(p..p + 4), be32(d, p + 4)) {
        let end = (p + 8).saturating_add(len as usize).min(d.len());
        if tag == b"MTrk" {
            tracks += 1;
            track(&d[p + 8..end], &mut song);
        }
        p = end;
    }
    song.tempos.sort_by_key(|t| t.0);
    Some((song, division, tracks))
}

/// Conversion des ticks en secondes en suivant les changements de tempo.
struct Clock(Vec<(u64, f64, f64)>);

impl Clock {
    fn new(song: &Song, division: u16) -> Option<Clock> {
        if division >= 0x8000 {
            // Division SMPTE : images par seconde et ticks par image, le tempo n'intervient pas.
            let per_second = f64::from(-i16::from((division >> 8) as u8 as i8)) * f64::from(division & 0xff);
            return (per_second > 0.0).then(|| Clock(vec![(0, 0.0, 1.0 / per_second)]));
        }
        if division == 0 {
            return None;
        }
        let step = |tempo: u32| f64::from(tempo) / 1e6 / f64::from(division);
        let mut points = vec![(0u64, 0.0, step(500_000))];
        for &(tick, tempo) in &song.tempos {
            let (from, seconds, per_tick) = *points.last()?;
            points.push((tick, seconds + (tick - from) as f64 * per_tick, step(tempo)));
        }
        Some(Clock(points))
    }

    fn at(&self, tick: u64) -> f64 {
        let (from, seconds, per_tick) = self.0[self.0.partition_point(|p| p.0 <= tick) - 1];
        seconds + (tick - from) as f64 * per_tick
    }
}

const MAX_NOTES: usize = 20_000;

#[derive(serde::Serialize)]
pub struct Score {
    pub bpm: f64,
    pub duration: f64,
    /// (début s, durée s, hauteur, vélocité, canal, programme)
    pub notes: Vec<(f64, f64, u8, u8, u8, u8)>,
}

/// Notes d'un fichier MIDI, pour la pré-écoute. None s'il n'en contient aucune lisible.
pub fn score(path: &Path) -> io::Result<Option<Score>> {
    Ok(notes(&read(path, MAX_READ)?))
}

fn notes(d: &[u8]) -> Option<Score> {
    let (mut song, division, _) = parse_midi(d)?;
    let clock = Clock::new(&song, division)?;
    let mut events = std::mem::take(&mut song.events);
    events.sort_by_key(|e| e.0);
    let mut programs = [0u8; 16];
    let mut open: HashMap<(u8, u8), VecDeque<(u64, u8, u8)>> = HashMap::new();
    let mut notes = Vec::new();
    let note = |on: u64, off: u64, key: u8, vel: u8, channel: u8, program: u8| {
        let start = clock.at(on);
        (start, (clock.at(off) - start).max(0.01), key & 0x7f, vel, channel, program)
    };
    for (tick, status, one, two) in events {
        let channel = status & 0x0f;
        match status & 0xf0 {
            0xc0 => programs[usize::from(channel)] = one,
            0x90 if two > 0 => open.entry((channel, one)).or_default().push_back((tick, two, programs[usize::from(channel)])),
            _ => {
                if let Some((on, vel, program)) = open.get_mut(&(channel, one)).and_then(VecDeque::pop_front) {
                    notes.push(note(on, tick, one, vel, channel, program));
                }
            }
        }
    }
    // Les notes jamais relâchées s'arrêtent à la fin du morceau.
    for ((channel, key), held) in open {
        notes.extend(held.into_iter().map(|(on, vel, program)| note(on, song.end.max(on), key, vel, channel, program)));
    }
    notes.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
    notes.truncate(MAX_NOTES);
    let duration = notes.iter().map(|n| n.0 + n.1).fold(clock.at(song.end), f64::max);
    let bpm = song.tempos.iter().find(|t| t.1 > 0).map_or(120.0, |t| (6e9 / f64::from(t.1)).round() / 100.0);
    (!notes.is_empty()).then_some(Score { bpm, duration, notes })
}

fn midi(d: &[u8]) -> Info {
    let mut info = Info::default();
    let Some((song, division, tracks)) = parse_midi(d) else { return info };
    info.bpm = song
        .tempos
        .first()
        .filter(|t| t.1 > 0)
        .map(|t| (6e9 / f64::from(t.1)).round() / 100.0);
    // Un do majeur est la valeur par défaut de nombreux logiciels : il n'apprend rien.
    info.key = song
        .key
        .filter(|(s, minor)| (-7..=7).contains(s) && (*s != 0 || *minor))
        .map(|(s, minor)| ((i32::from(s) * 7 + if minor { 9 } else { 0 }).rem_euclid(12) as u8, minor));
    if song.end > 0 {
        info.duration = Clock::new(&song, division).map(|c| c.at(song.end));
    }
    info.detail = format!("{} notes · {tracks} piste(s)", song.notes);
    info
}

/* ---------- archives ---------- */

fn extension(name: &str) -> String {
    let file = name.rsplit('/').next().unwrap_or(name);
    file.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).unwrap_or_default()
}

fn archive(path: &Path) -> io::Result<Info> {
    let mut zip = zip::ZipArchive::new(File::open(path)?).map_err(io::Error::other)?;
    let names: Vec<String> = zip
        .file_names()
        .filter(|n| !n.ends_with('/') && !n.starts_with("__MACOSX"))
        .map(str::to_string)
        .collect();
    let mut info = Info::default();
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for name in &names {
        let ext = extension(name);
        info.plugins.extend(by_ext(&ext).map(str::to_string));
        if family(&ext).is_some() {
            *counts.entry(ext).or_default() += 1;
        }
    }
    // Projet zippé (« zipped loop package ») : reprendre son tempo et ses plugins.
    let all: Vec<&str> = names.iter().map(String::as_str).collect();
    let package = loop_package(&all);
    info.project = package.is_some();
    if let Some(name) = package.or_else(|| all.iter().copied().find(|n| extension(n) == "flp")) {
        if let Ok(entry) = zip.by_name(name) {
            let mut data = Vec::new();
            if entry.size() <= MAX_READ && entry.take(MAX_READ).read_to_end(&mut data).is_ok() {
                let project = fl(&data, "flp");
                info.bpm = project.bpm;
                info.plugins.extend(project.plugins);
                if info.project {
                    info.artist = project.artist;
                }
            }
        }
    }
    info.plugins.truncate(60);
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    let main: Vec<String> = counts.iter().take(3).map(|(e, n)| format!("{n} {}", e.to_uppercase())).collect();
    let head = info.project.then(|| "Projet FL zippé".to_string());
    info.detail = [head.into_iter().chain([format!("{} fichiers", names.len())]).collect(), main].concat().join(" · ");
    Ok(info)
}

/// Projet d'un autre logiciel que FL Studio.
pub fn is_foreign_project(ext: &str) -> bool {
    ext != "flp" && PROJECT_EXT.contains(&ext)
}

/// Dans une archive sans aucun FLP, le projet d'un autre logiciel rangé au premier niveau. Les clips
/// et packs Ableton, qui accompagnent des banques de sons, ne font pas d'une archive un projet.
pub fn foreign_package<'a>(names: &[&'a str]) -> Option<&'a str> {
    if names.iter().any(|n| extension(n) == "flp") {
        return None;
    }
    top_level(names).into_iter().find(|n| {
        let ext = extension(n);
        is_foreign_project(&ext) && ext != "alc" && ext != "alp"
    })
}

/// Projet FL zippé (« zipped loop package ») : un FLP (ou plusieurs versions) au premier niveau de
/// l'archive, sans compter les dossiers qui emballent tout. Il reste en ZIP, FL l'ouvre tel quel.
pub fn loop_package<'a>(names: &[&'a str]) -> Option<&'a str> {
    top_level(names).into_iter().find(|n| extension(n) == "flp")
}

/// Fichiers d'une archive au premier niveau, sans compter les dossiers qui emballent tout.
fn top_level<'a>(names: &[&'a str]) -> Vec<&'a str> {
    let files: Vec<(&'a str, Vec<&str>)> = names
        .iter()
        .filter(|n| !n.ends_with(['/', '\\']))
        .map(|n| (*n, n.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect::<Vec<_>>()))
        .filter(|(_, p)| !p.is_empty() && !p.iter().any(|x| x.starts_with('.') || *x == "__MACOSX"))
        .collect();
    let mut depth = 0;
    while let Some(first) = files.first().and_then(|(_, p)| p.get(depth)) {
        if !files.iter().all(|(_, p)| p.len() > depth + 1 && p[depth] == *first) {
            break;
        }
        depth += 1;
    }
    files.iter().filter(|(_, p)| p.len() == depth + 1).map(|f| f.0).collect()
}

/// Contenu d'un ZIP (nom, taille décompressée), sans rien extraire.
pub fn zip_entries(path: &Path) -> anyhow::Result<(Vec<(String, u64)>, usize)> {
    let mut zip = zip::ZipArchive::new(File::open(path)?)?;
    let mut out = Vec::new();
    let total = zip.len();
    for i in 0..total {
        if out.len() >= MAX_LISTED {
            break;
        }
        let entry = zip.by_index_raw(i)?;
        if entry.is_file() && !entry.name().starts_with("__MACOSX") {
            out.push((entry.name().to_string(), entry.size()));
        }
    }
    Ok((out, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_other_software_projects_are_foreign() {
        assert!(is_foreign_project("als") && is_foreign_project("rpp"));
        assert!(!is_foreign_project("flp") && !is_foreign_project("wav"));
        assert!(foreign_package(&["Set Project/Set.als", "Set Project/Samples/a.wav"]).is_some());
        assert!(foreign_package(&["Set/Set.als", "Set/FL/Song.flp"]).is_none());
        assert!(foreign_package(&["Kit/Kicks/k.wav", "Kit/Demo/demo.als", "Kit/info.txt"]).is_none());
        assert!(foreign_package(&["Kit/Kicks/k.wav", "Kit/Kit.alp"]).is_none());
    }

    #[test]
    fn packs_keep_everything_but_programs() {
        for name in ["Samples/a.ncw", "Docs/manual.pdf", "readme", "Presets/x.fxp", "www.vendor.com/info.txt", "art.png", "bank.bin"] {
            assert!(kept(Path::new(name)), "{name}");
        }
        for name in ["Setup.exe", "run.BAT", "a/b.lnk", "Serum.vst3/Contents/x.bin", "Tool.app/Info.plist", ".DS_Store", "x/Thumbs.db", "__MACOSX/a.wav", "disk.iso"] {
            assert!(!kept(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn families_and_plugins() {
        assert_eq!(family("WAV"), Some("audio"));
        assert_eq!(family("SerumPreset"), Some("preset"));
        assert_eq!(family("mid"), Some("midi"));
        assert_eq!(family("flp"), Some("project"));
        assert_eq!(family("rar"), Some("archive"));
        assert_eq!(family("exe"), None);
        assert_eq!(plugin_from_path("P/Serum Presets/Bass/a.fxp", "fxp"), Some("Serum"));
        assert_eq!(plugin_from_path("P/Massive Drops/Vital/a.vital", "vital"), Some("Vital"));
        assert_eq!(plugin_from_path("P/Bass/a.fxp", "fxp"), None);
    }

    #[test]
    fn vst2_header() {
        let mut d = b"CcnK\0\0\0\0FPCh\0\0\0\x01XfsX".to_vec();
        d.resize(60, 0);
        assert_eq!(fxp(&d).plugins, ["Serum"]);
    }

    #[test]
    fn midi_tempo_key_duration() {
        // 96 ticks par noire, 120 BPM, la mineur, une note d'une noire.
        let body: &[u8] = &[
            0, 0xff, 0x51, 3, 0x07, 0xa1, 0x20, 0, 0xff, 0x59, 2, 0, 1, 0, 0x90, 60, 100, 96, 60, 0, 0, 0xff, 0x2f, 0,
        ];
        let mut d = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
        d.extend((body.len() as u32).to_be_bytes());
        d.extend(body);
        let i = midi(&d);
        assert_eq!((i.bpm, i.key, i.duration), (Some(120.0), Some((9, true)), Some(0.5)));
        assert!(i.detail.contains("1 notes"));
        midi(&d[..20]);
        let s = notes(&d).unwrap();
        assert_eq!((s.bpm, s.duration, s.notes), (120.0, 0.5, vec![(0.0, 0.5, 60, 100, 0, 0)]));
        assert!(notes(&d[..20]).is_none());
    }

    #[test]
    fn project_plugins() {
        let mut wrapper = 10u32.to_le_bytes().to_vec();
        wrapper.extend(54u32.to_le_bytes());
        wrapper.extend(5u64.to_le_bytes());
        wrapper.extend(b"Serum");
        let text = |s: &str| s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let mut events = vec![156u8];
        events.extend(140_000u32.to_le_bytes());
        for (id, data) in [(207u8, text("Nova")), (201, text("Fruity Wrapper")), (213, wrapper), (201, text("Fruity Limiter"))] {
            events.push(id);
            events.push(data.len() as u8);
            events.extend(data);
        }
        let mut d = b"FLhd\x06\0\0\0\0\0\x01\0\x60\0FLdt".to_vec();
        d.extend((events.len() as u32).to_le_bytes());
        d.extend(events);
        let i = fl(&d, "flp");
        assert_eq!(i.bpm, Some(140.0));
        assert_eq!(i.plugins, ["Serum", "Fruity Limiter"]);
        assert_eq!(i.artist, "Nova");
        fl(&d[..d.len() - 3], "flp");
    }
}
