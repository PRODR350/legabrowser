//! Import sans doublon : retrouver un pack déjà présent et n'y ajouter que ce qui manque.

use crate::auth::User;
use crate::search::Sql;
use crate::unpack::{bare, PARTS};
use rusqlite::{params_from_iter, Connection};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub struct Entry {
    pub root: String,
    pub rel: String,
    /// Chemin à l'intérieur du pack.
    pub inner: String,
    pub size: u64,
}

pub struct Pack {
    pub id: i64,
    pub name: String,
    /// Nom de son dossier sur le serveur.
    pub folder: String,
    pub uploaded: bool,
    pub owner: Option<i64>,
    pub shared: bool,
    pub files: Vec<Entry>,
}

/// Un fichier reçu : chemin dans l'envoi et taille.
pub type Incoming = (String, u64);

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_lowercase()
}

impl Pack {
    pub fn named(&self, name: &str) -> bool {
        same_name(&self.name, name) || same_name(&self.folder, name)
    }
}

/// Mots qui, en plus des rubriques, ne disent pas de quel pack il s'agit.
const VAGUE: &str = "build up buildup buildups full crunches punches attacks enhancers beats bars misc other others autres divers \
nouveau dossier fichiers du de new folder download downloads vol volume cd disc part";

/// Un nom qui ne désigne aucun pack, comme « Kicks » ou « Build Up 01 ».
pub fn vague(name: &str) -> bool {
    let name = name.to_lowercase();
    let mut words = name.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty());
    words.all(|w| PARTS.split_whitespace().chain(VAGUE.split_whitespace()).any(|v| v == w))
}

/// Un nom sans les mots qui varient d'un téléchargement à l'autre ; les numéros restent.
fn loose_name(name: &str) -> String {
    const NOISE: &str = "pack packs sample samples the copy copie final wav wavs";
    let name = name.to_lowercase();
    let words = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !NOISE.split(' ').any(|n| n == *w));
    words.collect::<Vec<_>>().join(" ")
}

/// Un pack présent sous un nom proche, sans être tout à fait le même.
pub fn near<'a>(packs: &'a [Pack], name: &str) -> Option<&'a Pack> {
    let wanted = loose_name(name);
    if wanted.is_empty() {
        return None;
    }
    packs.iter().find(|p| !p.named(name) && (loose_name(&p.name) == wanted || loose_name(&p.folder) == wanted))
}

/// Les packs que voit l'utilisateur, avec leurs fichiers.
pub fn load(c: &Connection, user: &User) -> rusqlite::Result<Vec<Pack>> {
    let vis = Sql::visible(user);
    let mut packs: BTreeMap<i64, Pack> = BTreeMap::new();
    let mut st = c.prepare(&format!(
        "SELECT p.id,p.name,p.source,p.owner_id,p.visibility,s.root,s.rel_path,s.size,p.dir
         FROM samples s JOIN packs p ON p.id=s.pack_id WHERE {}",
        vis.where_sql()
    ))?;
    let mut rows = st.query(params_from_iter(vis.params))?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let pack = match packs.entry(id) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let name: String = r.get(1)?;
                let uploaded = r.get::<_, String>(2)? == "up";
                let folder = if uploaded {
                    Path::new(&r.get::<_, String>(8)?).file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned())
                } else {
                    name.clone()
                };
                e.insert(Pack { id, name, folder, uploaded, owner: r.get(3)?, shared: r.get::<_, String>(4)? == "shared", files: Vec::new() })
            }
        };
        let rel: String = r.get(6)?;
        let inner = rel.split_once('/').map_or(rel.as_str(), |x| x.1).to_string();
        pack.files.push(Entry { root: r.get(5)?, rel, inner, size: r.get::<_, i64>(7)? as u64 });
    }
    Ok(packs.into_values().collect())
}

/// Le même titre, à la casse, aux espaces et à la ponctuation près.
pub fn same_name(a: &str, b: &str) -> bool {
    let a = bare(a);
    !a.is_empty() && a == bare(b)
}

/// Packs qui sont déjà celui qu'on envoie, le meilleur d'abord : même nom (de pack ou de dossier),
/// ou contenu largement commun sous un autre nom.
pub fn find<'a>(packs: &'a [Pack], user: i64, name: &str, incoming: &[Incoming], known: Option<i64>) -> Vec<&'a Pack> {
    let mut wanted: HashMap<(String, u64), usize> = HashMap::new();
    for (path, size) in incoming {
        *wanted.entry((file_name(path), *size)).or_default() += 1;
    }
    let mut found: Vec<(&Pack, bool, usize)> = packs
        .iter()
        .filter_map(|p| {
            let mut left = HashMap::new();
            let common = p
                .files
                .iter()
                .filter(|f| {
                    let key = (file_name(&f.inner), f.size);
                    let Some(max) = wanted.get(&key) else { return false };
                    let used = left.entry(key).or_insert(0);
                    *used += 1;
                    *used <= *max
                })
                .count();
            let same = p.named(name);
            let alike = common >= 5
                && (common * 5 >= incoming.len() * 4 || (common * 5 >= p.files.len() * 4 && common * 2 >= incoming.len()));
            let is = known == Some(p.id) || same || alike;
            is.then_some((p, same, common))
        })
        .collect();
    found.sort_by_key(|(p, same, common)| std::cmp::Reverse((known == Some(p.id), p.owner == Some(user), *same, *common, p.id)));
    found.into_iter().map(|f| f.0).collect()
}

/// Le pack qui peut recevoir les fichiers manquants : le sien, ou un pack partagé que des fichiers
/// communs relient à l'envoi (`linked`). Un pack posé dans le dossier principal doit en plus porter
/// le même nom, et « Divers » n'a pas de dossier. Un envoi privé ne finit pas dans un pack partagé.
pub fn target<'a>(
    found: &[&'a Pack],
    user: i64,
    name: &str,
    private: bool,
    others: bool,
    linked: impl Fn(i64) -> bool,
) -> Option<&'a Pack> {
    found.iter().copied().find(|p| {
        (p.owner == Some(user) || (others && p.shared && linked(p.id)))
            && !(private && p.shared)
            && (p.uploaded || (p.folder != "Divers" && p.named(name)))
    })
}

/// Associe chaque fichier reçu à un fichier existant de même taille que `same` reconnaît. Un
/// fichier existant ne sert qu'une fois ; ceux qui portent le même nom sont essayés d'abord.
pub fn pair<'a>(incoming: &[Incoming], found: &[&'a Pack], mut same: impl FnMut(usize, &Entry) -> bool) -> Vec<Option<(i64, &'a Entry)>> {
    let mut by_size: HashMap<u64, Vec<(i64, &'a Entry, bool)>> = HashMap::new();
    for p in found {
        for f in &p.files {
            by_size.entry(f.size).or_default().push((p.id, f, false));
        }
    }
    let mut out: Vec<Option<(i64, &Entry)>> = vec![None; incoming.len()];
    for named in [true, false] {
        for (i, (path, size)) in incoming.iter().enumerate() {
            if out[i].is_some() {
                continue;
            }
            let Some(candidates) = by_size.get_mut(size) else { continue };
            let name = file_name(path);
            let hit = candidates
                .iter_mut()
                .find(|c| !c.2 && (file_name(&c.1.inner) == name) == named && same(i, c.1));
            if let Some(c) = hit {
                c.2 = true;
                out[i] = Some((c.0, c.1));
            }
        }
    }
    out
}

pub fn same_content(a: &Path, b: &Path) -> bool {
    fn fill(f: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        let mut n = 0;
        while n < buffer.len() {
            match f.read(&mut buffer[n..])? {
                0 => break,
                read => n += read,
            }
        }
        Ok(n)
    }
    let compare = || -> std::io::Result<bool> {
        let (mut a, mut b) = (File::open(a)?, File::open(b)?);
        let (mut x, mut y) = (vec![0; 1 << 16], vec![0; 1 << 16]);
        loop {
            let n = fill(&mut a, &mut x)?;
            if n != fill(&mut b, &mut y)? || x[..n] != y[..n] {
                return Ok(false);
            }
            if n == 0 {
                return Ok(true);
            }
        }
    };
    compare().unwrap_or(false)
}

/// Sans lire le contenu : même nom au même endroit, à un dossier de tête près.
pub fn alike_path(incoming: &str, existing: &str) -> bool {
    let a: Vec<String> = incoming.split('/').map(str::to_lowercase).collect();
    let b: Vec<String> = existing.split('/').map(str::to_lowercase).collect();
    let common = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    let (short, long) = (a.len().min(b.len()), a.len().max(b.len()));
    common > 0 && ((common == short && long - short <= 1) || (short == long && long >= 3 && common == long - 1))
}

/// Où ranger un fichier manquant. Un même pack envoyé en dossier puis en ZIP n'a pas le même
/// premier niveau : on suit les fichiers déjà reconnus, sinon les noms des packs.
pub fn place(rel: &str, upload: &str, pack: &Pack, pairs: &[(&str, &str)]) -> String {
    let title = bare(&pack.name);
    let mut offsets: HashMap<(String, String), usize> = HashMap::new();
    for (incoming, existing) in pairs {
        let a: Vec<&str> = incoming.split('/').collect();
        let b: Vec<&str> = existing.split('/').collect();
        let common = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x.eq_ignore_ascii_case(y)).count();
        if common == 0 {
            continue;
        }
        let head = |v: &[&str]| v[..v.len() - common].iter().map(|s| format!("{s}/")).collect::<String>();
        let (from, to) = (head(&a), head(&b));
        // Ajouter un dossier à tout l'envoi n'a de sens que pour celui qui porte le nom du pack.
        if from.is_empty() && !to.is_empty() && bare(&to) != title {
            continue;
        }
        *offsets.entry((from, to)).or_default() += 1;
    }
    let best = offsets
        .iter()
        .filter(|((from, _), _)| rel.starts_with(from.as_str()))
        .max_by_key(|((from, to), n)| (**n, from.len(), to.clone()));
    if let Some(((from, to), _)) = best {
        return format!("{to}{}", &rel[from.len()..]);
    }
    let rest = match rel.split_once('/') {
        Some((first, rest)) if bare(first) == bare(upload) || bare(first) == title => rest,
        _ => rel,
    };
    let wrapper = pack
        .files
        .first()
        .and_then(|f| f.inner.split_once('/'))
        .map(|(first, _)| format!("{first}/"))
        .filter(|w| bare(w) == title && pack.files.iter().all(|f| f.inner.starts_with(w.as_str())));
    format!("{}{rest}", wrapper.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(id: i64, name: &str, owner: i64, shared: bool, files: &[(&str, u64)]) -> Pack {
        let files = files
            .iter()
            .map(|(inner, size)| Entry { root: "up".into(), rel: format!("{id}/{inner}"), inner: inner.to_string(), size: *size })
            .collect();
        Pack { id, name: name.into(), folder: name.into(), uploaded: true, owner: Some(owner), shared, files }
    }

    fn incoming(files: &[(&str, u64)]) -> Vec<Incoming> {
        files.iter().map(|(p, s)| (p.to_string(), *s)).collect()
    }

    #[test]
    fn doubtful_names_are_noticed() {
        for name in ["Kicks", "Build Up 01", "Drum Loops", "808", "Nouveau dossier (2)", "Fichiers du 05-12-2026", "Vol 3"] {
            assert!(vague(name), "{name}");
        }
        for name in ["Neon Drums", "OPS - Hardstyle Fills (Vol. 1)", "Cymatics Lofi"] {
            assert!(!vague(name), "{name}");
        }
        let packs = [pack(1, "Neon Drums", 2, true, &[("a.wav", 1)]), pack(2, "Dusk Vol 1", 2, true, &[("a.wav", 1)])];
        assert_eq!(near(&packs, "Neon Drums Sample Pack").map(|p| p.id), Some(1));
        assert_eq!(near(&packs, "neon-drums").map(|p| p.id), None);
        assert_eq!(near(&packs, "Dusk Vol 2").map(|p| p.id), None);
    }

    #[test]
    fn existing_packs_are_recognised() {
        let packs = [
            pack(1, "Neon Drums", 2, true, &[("Kicks/a.wav", 10), ("Kicks/b.wav", 11)]),
            pack(2, "Drums", 3, true, &[("z.wav", 99)]),
        ];
        let files = incoming(&[("neon_drums/Kicks/a.wav", 10), ("neon_drums/Kicks/c.wav", 12)]);
        let ids = |name: &str| find(&packs, 1, name, &files, None).iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(ids("neon-drums"), [1]);
        // Le même nom suffit à reconnaître ; sans fichier commun, le pack d'un autre n'est pas complété.
        assert_eq!(ids("Drums"), [2]);
        assert!(target(&find(&packs, 1, "Drums", &files, None), 1, "Drums", false, true, |_| false).is_none());
        let found = find(&packs, 1, "neon-drums", &files, None);
        assert!(target(&found, 1, "neon-drums", false, true, |_| true).is_some());
        assert!(target(&found, 1, "neon-drums", true, true, |_| true).is_none());
        // Un dossier posé à la main se complète aussi, s'il porte le même nom.
        let mut hand = pack(4, "Hand Kit", 0, true, &[("a.wav", 1)]);
        (hand.uploaded, hand.owner) = (false, None);
        assert!(target(&[&hand], 1, "hand-kit", false, true, |_| true).is_some());
        assert!(target(&[&hand], 1, "Other", false, true, |_| true).is_none());

        let matched = pair(&files, &found, |i, e| alike_path(&files[i].0, &e.inner));
        assert!(matched[0].is_some() && matched[1].is_none());
        let pairs = [(files[0].0.as_str(), "Kicks/a.wav")];
        assert_eq!(place(&files[1].0, "neon_drums", found[0], &pairs), "Kicks/c.wav");
        assert_eq!(place("Neon Drums/Kicks/d.wav", "Neon Drums", found[0], &[]), "Kicks/d.wav");
    }

    #[test]
    fn paths_must_agree() {
        assert!(alike_path("Neon/Kicks/a.wav", "Kicks/a.wav"));
        assert!(alike_path("a.wav", "A.WAV"));
        assert!(alike_path("Old/Kicks/a.wav", "New/Kicks/a.wav"));
        assert!(!alike_path("Kicks/a.wav", "Snares/a.wav"));
    }
}
