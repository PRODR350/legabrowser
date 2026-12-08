//! Métadonnées déduites du nom de fichier et de l'arborescence.

pub const AUDIO_EXT: [&str; 13] =
    ["wav", "mp3", "flac", "ogg", "aif", "aiff", "m4a", "aifc", "aac", "opus", "wma", "caf", "w64"];

pub const NOTES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// (catégorie, priorité quand un même nom en cite plusieurs, mots reconnus)
const CATEGORIES: &[(&str, u8, &[&str])] = &[
    ("808", 6, &["808", "808s"]),
    ("kick", 5, &["kick", "kicks", "kik", "kck", "bd", "bassdrum", "kickdrum"]),
    ("snare", 5, &["snare", "snares", "snr", "rim", "rims", "rimshot", "rimshots"]),
    ("clap", 5, &["clap", "claps", "clp", "snap", "snaps"]),
    ("hat", 5, &["hat", "hats", "hihat", "hihats", "hh", "chh", "ohh", "openhat", "openhats", "closedhat", "closedhats"]),
    ("cymbal", 5, &["cymbal", "cymbals", "cym", "crash", "crashes", "ride", "rides", "splash"]),
    ("tom", 5, &["tom", "toms"]),
    ("perc", 5, &["perc", "percs", "prc", "percussion", "percussions", "shaker", "shakers", "shk", "conga", "congas",
        "bongo", "bongos", "tambourine", "tambourines", "cowbell", "cowbells", "clave", "claves"]),
    ("drums", 0, &["drum", "drums", "break", "breaks", "breakbeat", "breakbeats", "top", "tops", "groove", "grooves", "fill", "fills"]),
    ("bass", 4, &["bass", "basses", "sub", "subs", "subbass", "reese"]),
    ("vocal", 7, &["vocal", "vocals", "voc", "vocs", "vox", "voice", "voices", "acapella", "acappella", "adlib", "adlibs", "chant", "chants"]),
    ("fx", 3, &["fx", "sfx", "riser", "risers", "rise", "impact", "impacts", "sweep", "sweeps", "downlifter", "downlifters",
        "uplifter", "uplifters", "transition", "transitions", "effect", "effects", "noise", "whoosh"]),
    ("pad", 1, &["pad", "pads"]),
    ("lead", 1, &["lead", "leads"]),
    ("pluck", 1, &["pluck", "plucks"]),
    ("arp", 1, &["arp", "arps", "arpeggio", "arpeggios", "arpeggiated"]),
    ("chord", 1, &["chord", "chords", "stab", "stabs"]),
    ("keys", 2, &["keys", "piano", "pianos", "rhodes", "organ", "organs", "epiano", "wurli"]),
    ("guitar", 2, &["guitar", "guitars", "gtr"]),
    ("strings", 2, &["strings", "string", "violin", "violins", "cello", "viola"]),
    ("brass", 2, &["brass", "horn", "horns", "sax", "saxophone", "trumpet", "flute", "flutes"]),
    ("synth", 0, &["synth", "synths"]),
    ("ambience", 0, &["ambience", "ambiences", "ambient", "atmos", "atmosphere", "atmospheres", "atm", "atmo", "texture",
        "textures", "drone", "drones", "foley"]),
    ("melody", 0, &["melody", "melodies", "melodic", "melo", "bell", "bells"]),
];

/// Noms de genres dont les mots ne désignent pas un type de son.
const GENRE_PHRASES: [&[&str]; 6] = [
    &["drum", "and", "bass"],
    &["drum", "n", "bass"],
    &["drum", "bass"],
    &["bass", "house"],
    &["future", "bass"],
    &["melodic", "techno"],
];

/// Sons frappés : un nom de pack ou un tempo ne suffit pas à en faire des boucles.
const HITS: [&str; 9] = ["808", "kick", "snare", "clap", "hat", "cymbal", "tom", "perc", "fx"];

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

/// Premier genre cité par un nom de pack, de dossier de compilation ou une saisie.
pub fn named_genre(name: &str) -> Option<&'static str> {
    genre_in(name, true)
}

/// Le dossier source prime, puis le nom du fichier, le genre saisi et le nom du pack.
/// Une saisie libre reste utilisable même si elle ne figure pas dans notre liste de genres.
pub fn sample_genre(pack: &str, typed: &str, inner: &str) -> String {
    inner
        .rsplit('/')
        .skip(1)
        .find_map(|folder| genre_in(folder, false))
        .or_else(|| inner.rsplit('/').next().and_then(|file| genre_in(file, false)))
        .map(str::to_string)
        .or_else(|| typed.split(',').map(str::trim).find(|s| !s.is_empty()).map(str::to_string))
        .or_else(|| {
            let detected = self::genre(pack, inner);
            (!detected.is_empty()).then(|| detected.to_string())
        })
        .unwrap_or_default()
}

/// Mots qui, avec un genre, ne nomment toujours pas un pack précis.
const GROUPING: &str = "compilation compilations compil collection collections bundle bundles packs";
const FILLER: &str = "pack sample samples sound sounds music kit kits type the de des du mes and";

/// Les mots d'un nom une fois les genres retirés, et si un genre y figurait.
fn without_genres(name: &str) -> (String, bool) {
    let mut words = format!(" {} ", lower_tokens(&name.replace('&', " and ")).join(" "));
    let mut named = false;
    for pattern in GENRES.iter().flat_map(|g| g.2.iter()) {
        let pattern = format!(" {pattern} ");
        while words.contains(&pattern) {
            words = words.replacen(&pattern, " ", 1);
            named = true;
        }
    }
    (words, named)
}

/// Les mots qui distinguent un nom : ni genre, ni rubrique, ni remplissage, ni numéro.
pub fn own_words(name: &str) -> Vec<String> {
    without_genres(name)
        .0
        .split_whitespace()
        .filter(|w| !GROUPING.split(' ').chain(FILLER.split(' ')).any(|f| f == *w) && !crate::unpack::is_part(w))
        .filter(|w| w.len() > 1 && !["vol", "volume"].contains(w) && !w.chars().any(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

/// Un nom qui ne désigne qu'un genre ou une compilation, comme « Trap » ou « Packs Tech House ».
pub fn is_group_name(name: &str) -> bool {
    let (words, mut named) = without_genres(name);
    words.split_whitespace().all(|w| {
        let grouping = GROUPING.split(' ').any(|g| g == w);
        named |= grouping;
        grouping || FILLER.split(' ').any(|f| f == w) || w.chars().all(|c| c.is_ascii_digit())
    }) && named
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

fn lower_tokens(s: &str) -> Vec<String> {
    tokens(s).iter().map(|t| t.to_lowercase()).collect()
}

/// Mots d'un nom, même collés : "KickLoop01" donne kick, loop, 01 ; "808s" reste entier.
fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in tokens(s) {
        let c: Vec<char> = token.chars().collect();
        let mut from = 0;
        for i in 1..=c.len() {
            let cut = i == c.len()
                || (c[i - 1].is_lowercase() && c[i].is_uppercase())
                || (c[i - 1].is_alphabetic() && c[i].is_ascii_digit())
                || (c[i - 1].is_uppercase() && c[i].is_uppercase() && c.get(i + 1).is_some_and(|n| n.is_lowercase()));
            if !cut {
                continue;
            }
            let word: String = c[from..i].iter().collect::<String>().to_lowercase();
            from = i;
            if let Some(rest) = word.strip_prefix("808").filter(|r| r.len() > 1) {
                out.push("808".into());
                push_word(&mut out, rest);
            } else {
                push_word(&mut out, &word);
            }
        }
    }
    for phrase in GENRE_PHRASES {
        if let Some(at) = out.windows(phrase.len()).position(|w| w.iter().zip(phrase).all(|(a, b)| a == b)) {
            out.drain(at..at + phrase.len());
        }
    }
    out
}

/// Sépare "drumloop" ou "oneshot", écrits d'un seul tenant.
fn push_word(out: &mut Vec<String>, word: &str) {
    for end in ["loops", "loop", "shots", "shot"] {
        if let Some(start) = word.strip_suffix(end).filter(|s| s.len() >= 2) {
            out.push(start.into());
            out.push(end.into());
            return;
        }
    }
    out.push(word.into());
}

fn kind_of(words: &[String]) -> Option<&'static str> {
    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    match (has(&["loop", "loops", "looped"]), has(&["shot", "shots", "hit", "hits"])) {
        (true, false) => Some("loop"),
        (false, true) => Some("oneshot"),
        _ => None,
    }
}

/// Catégories citées par un nom : (catégorie, priorité), dans l'ordre des mots.
fn found_in(words: &[String]) -> Vec<(&'static str, u8)> {
    let mut found: Vec<(&'static str, u8)> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let next = words.get(i + 1).map_or("", String::as_str);
        let previous = i.checked_sub(1).map_or("", |p| words[p].as_str());
        // "bass drum" et "cow bell" désignent un seul instrument.
        let name = match w.as_str() {
            "bass" if next == "drum" || next == "drums" => "kick",
            "drum" | "drums" if previous == "bass" => continue,
            "bell" | "bells" if previous == "cow" => "perc",
            _ => match CATEGORIES.iter().find(|c| c.2.contains(&w.as_str())) {
                Some(c) => c.0,
                None => continue,
            },
        };
        let rank = CATEGORIES.iter().find(|c| c.0 == name).map_or(0, |c| c.1);
        found.push((name, rank));
    }
    // « 808 Kick » est un kick de TR-808 ; « 808 Bass » reste une 808.
    if found.iter().any(|f| f.1 == 5) {
        found.retain(|f| f.0 != "808");
    }
    found
}

fn strongest(found: &[(&'static str, u8)]) -> Option<(&'static str, u8)> {
    found.iter().copied().max_by_key(|f| f.1)
}

/// Le nom du fichier prime, puis les dossiers du plus proche au plus lointain, puis le pack.
fn categorize(own: &[String], folders: &[Vec<String>], pack: &[String]) -> &'static str {
    let named = found_in(own);
    let folder = folders.iter().find_map(|f| strongest(&found_in(f)));
    if let Some(best) = strongest(&named) {
        if let Some(f) = folder {
            if named.iter().any(|n| n.0 == f.0) {
                return f.0;
            }
            // Un mot vague dans le nom ("drum", "synth") cède à un dossier précis.
            if best.1 == 0 && f.1 > 0 {
                return f.0;
            }
        }
        return best.0;
    }
    if let Some(f) = folder {
        return f.0;
    }
    let mut guess: Vec<&str> = found_in(pack).iter().map(|f| f.0).collect();
    guess.dedup();
    match guess[..] {
        [one] if !["melody", "ambience", "synth"].contains(&one) => one,
        _ => "autre",
    }
}

/// Un fichier dont le nom ne dit rien : long, c'est une boucle, sauf pour les sons qui résonnent.
pub fn kind_from_duration(duration: f64, category: &str) -> &'static str {
    let rings = ["808", "kick", "snare", "clap", "tom", "cymbal", "fx", "ambience"].contains(&category);
    if duration >= 2.5 && !rings { "loop" } else { "oneshot" }
}

/// Chemin soumis à `parse` : le vrai nom du pack à la place du premier niveau.
pub fn sorting_path(pack: &str, rel: &str) -> String {
    format!("{}/{}", pack.replace('/', " "), rel.split_once('/').map_or(rel, |x| x.1))
}

pub fn parse(rel_path: &str) -> NameMeta {
    let mut parts: Vec<&str> = rel_path.split('/').collect();
    let file = parts.pop().unwrap_or("");
    let stem = file.rsplit_once('.').map(|x| x.0).unwrap_or(file);
    let toks = tokens(stem);
    let pack = parts.first().map(|p| words(p)).unwrap_or_default();
    let mut own = words(stem);
    // Beaucoup de fichiers répètent le nom du pack : ses mots ne décrivent pas le son.
    if !pack.is_empty() && own.len() > pack.len() && own.starts_with(&pack) {
        own.drain(..pack.len());
    }
    // Le dossier racine d'un import porte souvent le nom du pack : il ne range rien.
    let folders: Vec<Vec<String>> = parts.iter().skip(1).rev().map(|p| words(p)).filter(|w| *w != pack).collect();
    let category = categorize(&own, &folders, &pack);

    let named = std::iter::once(&own).chain(&folders).find_map(|w| kind_of(w));
    let key = find_key(&toks);
    let bpm = find_bpm(&toks, named == Some("loop") || key.is_some());
    let hit = HITS.contains(&category);
    let kind = named.or_else(|| if hit { None } else { bpm.map(|_| "loop").or_else(|| kind_of(&pack)) });

    let mut tags: Vec<String> = Vec::new();
    for p in parts.iter().skip(1) {
        let t = p.trim().to_lowercase().replace(',', " ");
        if !t.is_empty() && !tags.contains(&t) {
            tags.push(t);
        }
    }
    // Des mots-clés stables rendent aussi les samples trouvables quand le nom du dossier est vague.
    for tag in [category, kind.unwrap_or("")] {
        if !tag.is_empty() && tag != "autre" && !tags.iter().any(|t| t == tag) {
            tags.push(tag.to_string());
        }
    }
    NameMeta { bpm, key, kind, category, tags }
}

/// « A min » ; la note seule quand le mode est inconnu.
pub fn key_label(note: u8, mode: &str) -> String {
    format!("{} {}", NOTES[(note % 12) as usize], mode).trim_end().to_string()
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
        assert!(m.tags.contains(&"bass".to_string()) && m.tags.contains(&"loop".to_string()));
        assert_eq!(parse("a/Synth F# minor 140bpm.wav").key, Some((6, true)));
        assert_eq!(parse("a/Pad Bbmaj.wav").key, Some((10, false)));
        let k = parse("Drums/Kicks/Kick 01.wav");
        assert_eq!((k.bpm, k.key, k.category), (None, None, "kick"));
        assert_eq!(parse("x/I am here.wav").key, None);
    }

    #[test]
    fn sorting() {
        let of = |p: &str| {
            let m = parse(p);
            (m.category, m.kind)
        };
        // Le nom du pack ne transforme pas tout en boucles.
        assert_eq!(of("Loop Test/Kicks/Kick Test.wav"), ("kick", None));
        assert_eq!(of("Loop Test/808/808 Sub.wav"), ("808", None));
        assert_eq!(of("Loop Test/Loop Test/Kicks/Kick Test.wav"), ("kick", None));
        assert_eq!(of("Bass House/Bass House/x/Atom 1.wav").0, "autre");
        assert_eq!(of("Loop Test/Lead/Lead Loop 140bpm Am.wav"), ("lead", Some("loop")));
        assert_eq!(of("Kit/One Shots/KickHard01.wav"), ("kick", Some("oneshot")));
        assert_eq!(of("Kit/Loops/TopLoop_03.wav"), ("drums", Some("loop")));
        assert_eq!(of("Kit/Drum Loops/drumloop12.wav"), ("drums", Some("loop")));
        assert_eq!(of("Kit/One Shots/Snare Loop.wav"), ("snare", Some("loop")));
        assert_eq!(of("Kit/Kicks/Drum_01.wav").0, "kick");
        assert_eq!(of("Kit/Leads/Synth 01.wav").0, "lead");
        assert_eq!(of("Kit/x/Synth Bass 2.wav").0, "bass");
        assert_eq!(of("Kit/x/Piano Chords.wav").0, "keys");
        assert_eq!(of("Kit/x/Vocal Chop FX.wav").0, "vocal");
        assert_eq!(of("Kit/x/TR808 Kick.wav").0, "kick");
        assert_eq!(of("Kit/x/808Bass_Dm.wav").0, "808");
        assert_eq!(of("Kit/x/Bass Drum 4.wav").0, "kick");
        assert_eq!(of("Kit/x/CowBell.wav").0, "perc");
        assert_eq!(of("Kit/x/HiHatOpen.wav").0, "hat");
        assert_eq!(of("Drum & Bass Vol 1/x/Atom 1.wav").0, "autre");
        assert_eq!(of("Future Bass/x/Atom 1.wav").0, "autre");
        assert_eq!(of("Dark Lead Pack/Dark Lead Pack Kick 1.wav").0, "kick");
        assert_eq!(of("Trap Claps/01.wav").0, "clap");
        assert_eq!(kind_from_duration(3.0, "kick"), "oneshot");
        assert_eq!(kind_from_duration(3.0, "lead"), "loop");
    }

    #[test]
    fn compilation_names() {
        for name in ["Trap", "Packs Tech House", "Drum & Bass Collection", "Compilation 2024"] {
            assert!(is_group_name(name), "{name}");
        }
        for name in ["Trap Essentials", "Neon Drums", "KSHMR Vol 3", "Samples"] {
            assert!(!is_group_name(name), "{name}");
        }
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
        assert_eq!(sample_genre("Techno Tools", "House", "Kicks/Kick.wav"), "House");
        assert_eq!(sample_genre("Techno Tools", "House", "Drum & Bass/Kick.wav"), "Drum & Bass");
        assert_eq!(sample_genre("Kit", "", "Drums/Trap Kick.wav"), "Trap");
        assert_eq!(sample_genre("Kit", "Future Garage", "Drums/Kick.wav"), "Future Garage");
    }

    #[test]
    fn harmony() {
        assert_eq!(camelot(9, true), "8A");
        assert_eq!(camelot(0, false), "8B");
        assert!(compatible_keys(9, true).contains(&(0, false)));
    }
}
