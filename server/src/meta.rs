//! Métadonnées déduites du nom de fichier et de l'arborescence.

pub const AUDIO_EXT: [&str; 7] = ["wav", "mp3", "flac", "ogg", "aif", "aiff", "m4a"];

pub const NOTES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

const CATEGORIES: &[(&str, &[&str])] = &[
    ("808", &["808", "808s"]),
    ("kick", &["kick", "kicks", "kik", "bd", "bassdrum"]),
    ("snare", &["snare", "snares", "snr", "rim", "rimshot"]),
    ("clap", &["clap", "claps", "snap", "snaps"]),
    ("hat", &["hat", "hats", "hihat", "hihats", "hh", "openhat", "closedhat"]),
    ("cymbal", &["cymbal", "cymbals", "crash", "ride", "splash"]),
    ("tom", &["tom", "toms"]),
    ("perc", &["perc", "percs", "percussion", "shaker", "conga", "bongo", "tambourine"]),
    ("drums", &["drum", "drums", "break", "breaks", "breakbeat", "top", "tops", "groove"]),
    ("bass", &["bass", "basses", "sub", "reese"]),
    ("vocal", &["vocal", "vocals", "vox", "voice", "acapella", "adlib", "chant"]),
    ("fx", &["fx", "sfx", "riser", "impact", "sweep", "downlifter", "uplifter", "transition", "effect", "effects"]),
    ("pad", &["pad", "pads"]),
    ("lead", &["lead", "leads"]),
    ("pluck", &["pluck", "plucks"]),
    ("arp", &["arp", "arps", "arpeggio"]),
    ("chord", &["chord", "chords", "stab", "stabs"]),
    ("keys", &["keys", "piano", "rhodes", "organ", "epiano"]),
    ("guitar", &["guitar", "guitars", "gtr"]),
    ("strings", &["strings", "violin", "cello", "viola"]),
    ("brass", &["brass", "horn", "horns", "sax", "trumpet", "flute"]),
    ("synth", &["synth", "synths"]),
    ("ambience", &["ambience", "ambient", "atmos", "atmosphere", "texture", "drone", "foley"]),
    ("melody", &["melody", "melodies", "melodic", "melo"]),
];

pub const DRUM_CATEGORIES: [&str; 8] =
    ["kick", "snare", "clap", "hat", "cymbal", "tom", "perc", "drums"];

/// Genres reconnus dans les noms, les plus précis d'abord. `true` : mot trop courant pour un son ou
/// un dossier, il ne compte que dans le nom du pack.
const GENRES: &[(&str, bool, &[&str])] = &[
    ("Afro House", false, &["afro house", "afrohouse"]),
    ("Tech House", false, &["tech house", "techhouse"]),
    ("Deep House", false, &["deep house", "deephouse"]),
    ("Bass House", false, &["bass house", "basshouse"]),
    ("Future House", false, &["future house"]),
    ("Slap House", false, &["slap house", "slaphouse"]),
    ("Progressive House", false, &["progressive house"]),
    ("Melodic Techno", false, &["melodic techno"]),
    ("Hard Techno", false, &["hard techno", "hardtechno"]),
    ("Psytrance", false, &["psytrance", "psy trance"]),
    ("Drum & Bass", false, &["drum and bass", "drum n bass", "drumnbass", "dnb", "d n b", "neurofunk"]),
    ("Jungle", false, &["jungle"]),
    ("Future Bass", false, &["future bass", "futurebass"]),
    ("Dubstep", false, &["dubstep", "riddim"]),
    ("UK Garage", false, &["uk garage", "ukg", "speed garage", "2step", "2 step"]),
    ("Hardstyle", false, &["hardstyle"]),
    ("Hardcore", false, &["hardcore", "frenchcore"]),
    ("Phonk", false, &["phonk"]),
    ("Drill", false, &["uk drill", "ny drill"]),
    ("Drill", true, &["drill"]),
    ("Cloud Rap", false, &["cloud rap"]),
    ("Boom Bap", false, &["boom bap", "boombap"]),
    ("Lo-Fi", false, &["lofi", "lo fi"]),
    ("Trap", false, &["trap"]),
    ("Hip-Hop", false, &["hip hop", "hiphop"]),
    ("R&B", false, &["rnb", "r and b", "r n b"]),
    ("Amapiano", false, &["amapiano"]),
    ("Afrobeat", false, &["afrobeat", "afrobeats", "afro beat", "afro beats"]),
    ("Dancehall", false, &["dancehall"]),
    ("Reggaeton", false, &["reggaeton"]),
    ("Moombahton", false, &["moombahton"]),
    ("Reggae", false, &["reggae"]),
    ("Baile Funk", false, &["baile funk", "brazilian funk"]),
    ("Jersey Club", false, &["jersey club"]),
    ("Synthwave", false, &["synthwave", "synth wave", "retrowave"]),
    ("Vaporwave", false, &["vaporwave"]),
    ("Hyperpop", false, &["hyperpop"]),
    ("Techno", false, &["techno"]),
    ("Trance", false, &["trance"]),
    ("House", false, &["house"]),
    ("EDM", false, &["edm", "big room", "bigroom"]),
    ("Electro", false, &["electro"]),
    ("Nu Disco", false, &["nu disco", "nudisco"]),
    ("Disco", false, &["disco"]),
    ("Funk", false, &["funk"]),
    ("Soul", false, &["soul"]),
    ("Jazz", false, &["jazz"]),
    ("Blues", false, &["blues"]),
    ("Latin", false, &["latin"]),
    ("Downtempo", false, &["downtempo"]),
    ("Chillout", false, &["chillout", "chill out"]),
    ("Metal", false, &["heavy metal", "metalcore"]),
    ("Rock", true, &["rock"]),
    ("Pop", true, &["pop"]),
    ("Cinematic", true, &["cinematic"]),
    ("Ambient", true, &["ambient"]),
];

fn genre_in(name: &str, pack: bool) -> Option<&'static str> {
    let words = format!(" {} ", lower_tokens(&name.replace('&', " and ")).join(" "));
    GENRES
        .iter()
        .find(|(_, only_pack, patterns)| (pack || !only_pack) && patterns.iter().any(|p| words.contains(&format!(" {p} "))))
        .map(|g| g.0)
}

/// Genre musical d'après les dossiers du fichier, du plus proche au plus lointain, puis le nom du
/// pack ; vide si aucun nom n'en cite.
pub fn genre_names() -> impl Iterator<Item = &'static str> {
    GENRES.iter().map(|g| g.0)
}

pub fn genre(pack: &str, inner: &str) -> &'static str {
    inner.rsplit('/').skip(1).find_map(|f| genre_in(f, false)).or_else(|| genre_in(pack, true)).unwrap_or("")
}

pub struct NameMeta {
    pub bpm: Option<f64>,
    pub key: Option<(u8, bool)>,
    pub kind: Option<&'static str>,
    pub category: &'static str,
    pub tags: Vec<String>,
}

fn tokens(s: &str) -> Vec<&str> {
    s.split(|c: char| !(c.is_alphanumeric() || c == '#'))
        .filter(|t| !t.is_empty())
        .collect()
}

fn mode_word(w: &str) -> Option<bool> {
    match w.to_ascii_lowercase().as_str() {
        "m" | "min" | "minor" => Some(true),
        "maj" | "major" => Some(false),
        _ => None,
    }
}

/// Lit "Am", "F#min", "Bbmaj", "C#" ; renvoie (note, mineur) et si le mode était écrit.
pub fn parse_key_token(t: &str) -> Option<((u8, bool), bool)> {
    let mut chars = t.chars();
    let letter = chars.next()?;
    let base: i32 = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = chars.as_str();
    let (shift, rest) = if let Some(r) = rest.strip_prefix('#') {
        (1, r)
    } else if let Some(r) = rest.strip_prefix('b') {
        (-1, r)
    } else {
        (0, rest)
    };
    let note = (base + shift).rem_euclid(12) as u8;
    if rest.is_empty() {
        // Une lettre seule est trop ambiguë.
        return (shift != 0).then_some(((note, false), false));
    }
    mode_word(rest).map(|minor| ((note, minor), true))
}

fn find_key(toks: &[&str]) -> Option<(u8, bool)> {
    let mut bare = None;
    for (i, t) in toks.iter().enumerate() {
        // "A minor", "F# maj", "C key"
        let single = t.len() == 1 && t.chars().all(|c| ('A'..='G').contains(&c));
        let next_mode = toks.get(i + 1).filter(|w| w.len() >= 3).and_then(|w| mode_word(w));
        if let Some(minor) = next_mode {
            if single {
                let k = parse_key_token(&format!("{t}maj"))?.0;
                return Some((k.0, minor));
            }
            if let Some((k, false)) = parse_key_token(t) {
                return Some((k.0, minor));
            }
        }
        match parse_key_token(t) {
            Some((k, true)) => return Some(k),
            Some((k, false)) => bare = Some(k),
            None => {}
        }
    }
    bare
}

fn find_bpm(toks: &[&str], loop_hint: bool) -> Option<f64> {
    let valid = |n: u32| (50..=220).contains(&n).then_some(n as f64);
    let lower: Vec<String> = toks.iter().map(|t| t.to_ascii_lowercase()).collect();
    for (i, t) in lower.iter().enumerate() {
        if let Some(n) = t.strip_suffix("bpm").or_else(|| t.strip_prefix("bpm")) {
            if let Ok(n) = n.parse() {
                return valid(n);
            }
        }
        if t == "bpm" {
            let around = [i.checked_sub(1), Some(i + 1)];
            for j in around.into_iter().flatten() {
                if let Some(v) = lower.get(j).and_then(|x| x.parse().ok()).and_then(valid) {
                    return Some(v);
                }
            }
        }
    }
    if loop_hint {
        return lower
            .iter()
            .filter(|t| t.len() >= 2)
            .filter_map(|t| t.parse::<u32>().ok())
            .rfind(|n| (60..=200).contains(n))
            .map(f64::from);
    }
    None
}

fn category_of(toks: &[String]) -> Option<&'static str> {
    CATEGORIES
        .iter()
        .find(|(_, words)| toks.iter().any(|t| words.contains(&t.as_str())))
        .map(|(name, _)| *name)
}

fn lower_tokens(s: &str) -> Vec<String> {
    tokens(s).iter().map(|t| t.to_lowercase()).collect()
}

pub fn parse(rel_path: &str) -> NameMeta {
    let mut parts: Vec<&str> = rel_path.split('/').collect();
    let file = parts.pop().unwrap_or("");
    let stem = file.rsplit_once('.').map(|x| x.0).unwrap_or(file);
    let toks = tokens(stem);
    let all: Vec<String> = lower_tokens(rel_path);

    let has = |words: &[&str]| all.iter().any(|t| words.contains(&t.as_str()));
    let kind = if has(&["oneshot", "oneshots", "shot", "shots", "hit", "hits"]) {
        Some("oneshot")
    } else if has(&["loop", "loops"]) {
        Some("loop")
    } else {
        None
    };
    let key = find_key(&toks);
    let bpm = find_bpm(&toks, kind == Some("loop") || key.is_some());
    let kind = kind.or(bpm.map(|_| "loop"));

    // Le nom du fichier prime, puis les dossiers du plus proche au plus lointain.
    let category = category_of(&lower_tokens(stem))
        .or_else(|| parts.iter().rev().find_map(|p| category_of(&lower_tokens(p))))
        .unwrap_or("autre");

    let mut tags: Vec<String> = Vec::new();
    for p in parts.iter().skip(1) {
        let t = p.trim().to_lowercase().replace(',', " ");
        if !t.is_empty() && !tags.contains(&t) {
            tags.push(t);
        }
    }
    NameMeta { bpm, key, kind, category, tags }
}

pub fn key_label(note: u8, mode: &str) -> String {
    format!("{} {}", NOTES[(note % 12) as usize], mode)
}

/// Code Camelot (roue harmonique).
pub fn camelot(note: u8, minor: bool) -> String {
    let rel_major = if minor { (note + 3) % 12 } else { note % 12 };
    let number = (u32::from(rel_major) * 7 + 7) % 12 + 1;
    format!("{number}{}", if minor { 'A' } else { 'B' })
}

/// Tonalités mixables : identique, relative, et voisines sur le cercle des quintes.
pub fn compatible_keys(note: u8, minor: bool) -> [(u8, bool); 4] {
    let relative = if minor { ((note + 3) % 12, false) } else { ((note + 9) % 12, true) };
    [(note, minor), relative, ((note + 7) % 12, minor), ((note + 5) % 12, minor)]
}

/// Accepte "A", "Am", "f#min", "bbmaj" tapés par l'utilisateur.
pub fn parse_user_key(s: &str) -> Option<(u8, Option<bool>)> {
    let s = s.trim().replace(' ', "");
    let mut c = s.chars();
    let norm = format!("{}{}", c.next()?.to_ascii_uppercase(), c.as_str());
    if norm.len() == 1 {
        return parse_key_token(&format!("{norm}maj")).map(|(k, _)| (k.0, None));
    }
    parse_key_token(&norm).map(|(k, explicit)| (k.0, explicit.then_some(k.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename() {
        let m = parse("Pack/Bass Loops/LS_bass_loop_128_Am.wav");
        assert_eq!(m.bpm, Some(128.0));
        assert_eq!(m.key, Some((9, true)));
        assert_eq!(m.kind, Some("loop"));
        assert_eq!(m.category, "bass");
        assert_eq!(parse("a/Synth F# minor 140bpm.wav").key, Some((6, true)));
        assert_eq!(parse("a/Pad Bbmaj.wav").key, Some((10, false)));
        let k = parse("Drums/Kicks/Kick 01.wav");
        assert_eq!((k.bpm, k.key, k.category), (None, None, "kick"));
        assert_eq!(parse("x/I am here.wav").key, None);
    }

    #[test]
    fn genres() {
        assert_eq!(genre("Afro House Essentials", "Drums/kick.wav"), "Afro House");
        assert_eq!(genre("Vol 1", "Drum&Bass/Breaks/a.wav"), "Drum & Bass");
        assert_eq!(genre("Techno Tools", "Lo-Fi/Keys/a.wav"), "Lo-Fi");
        assert_eq!(genre("R&B Vocals", "a.wav"), "R&B");
        // « Ambient » désigne le plus souvent un type de son quand c'est un dossier.
        assert_eq!(genre("Kit", "Ambient/a.wav"), "");
        assert_eq!(genre("Dark Ambient", "a.wav"), "Ambient");
        assert_eq!(genre("Warehouse", "Trapdoor/house.wav"), "");
    }

    #[test]
    fn harmony() {
        assert_eq!(camelot(9, true), "8A");
        assert_eq!(camelot(0, false), "8B");
        assert!(compatible_keys(9, true).contains(&(0, false)));
    }
}
