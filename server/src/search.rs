//! Recherche multicritère sur les samples.

use crate::auth::User;
use crate::error::{not_found, Res};
use crate::{meta, Shared};
use axum::extract::{Path, Query, State};
use axum::Json;
use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection, Row};
use std::collections::HashMap;
use std::path::{Component, Path as FsPath};
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Default)]
#[serde(default)]
pub struct Filter {
    pub q: String,
    pub key: String,
    pub mode: String,
    pub compatible: String,
    pub bpm_min: String,
    pub bpm_max: String,
    pub bpm_double: String,
    pub kind: String,
    pub category: String,
    pub pack: String,
    pub tag: String,
    pub ext: String,
    pub family: String,
    pub plugin: String,
    pub genre: String,
    /// "up" : les seuls fichiers importés par les utilisateurs.
    pub root: String,
    pub dur_min: String,
    pub dur_max: String,
    pub folder: Option<String>,
    pub owner: String,
    pub favorite: String,
    pub collection: String,
    /// Identifiants séparés par des virgules : les fichiers écoutés récemment sur cet appareil.
    pub ids: String,
    pub sort: String,
    pub dir: String,
    pub seed: String,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    /// Les effectifs ne sont demandés que pour la première page d'une recherche.
    pub facets: String,
}

#[derive(Serialize)]
pub struct Sample {
    pub id: i64,
    pub name: String,
    pub filename: String,
    pub pack_id: i64,
    pub pack: String,
    pub owner: Option<String>,
    pub root: String,
    pub rel_path: String,
    /// Chemin sous la bibliothèque partagée, utilisable sur un disque réseau Windows.
    pub disk_rel_path: Option<String>,
    #[serde(skip)]
    pub pack_dir: String,
    pub folder: String,
    pub ext: String,
    pub size: i64,
    pub mtime: i64,
    pub duration: Option<f64>,
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
    pub bit_depth: Option<i64>,
    pub bpm: Option<f64>,
    pub bpm_src: Option<String>,
    pub key: Option<String>,
    pub key_src: Option<String>,
    pub camelot: Option<String>,
    pub kind: Option<String>,
    pub category: String,
    pub tags: Vec<String>,
    pub peaks: Vec<u8>,
    pub status: i64,
    pub downloads: i64,
    pub favorite: bool,
    pub editable: bool,
    pub family: String,
    pub plugins: Vec<String>,
    pub info: String,
    /// Le pack a une image de couverture.
    pub cover: bool,
    /// Genre saisi pour le pack, sinon celui que citent ses noms.
    pub genre: String,
    /// Exemplaires identiques réunis sur cette ligne par la recherche.
    pub copies: i64,
}

const FROM: &str = "FROM samples s JOIN packs p ON p.id=s.pack_id LEFT JOIN users u ON u.id=p.owner_id";

const COLUMNS: &str = "s.id,s.name,s.filename,p.id,p.name,u.username,s.root,s.rel_path,s.folder,s.ext,
    s.size,s.duration,s.sample_rate,s.channels,s.bit_depth,s.bpm,s.bpm_src,s.key_note,s.key_mode,
    s.key_src,s.kind,s.category,s.tags,s.peaks,s.status,s.downloads,p.owner_id,s.family,s.plugins,s.info,p.cover<>'',
    CASE WHEN p.genre<>'' THEN p.genre ELSE s.genre END,s.mtime,p.dir";

/// Genres d'un fichier séparés par de simples virgules ; plusieurs si on les a saisis ainsi.
const GENRE: &str = "REPLACE(CASE WHEN p.genre<>'' THEN p.genre ELSE s.genre END,', ',',')";

#[derive(Default)]
pub struct Sql {
    pub clauses: Vec<String>,
    pub params: Vec<Value>,
}

impl Sql {
    fn add(&mut self, clause: impl Into<String>, values: impl IntoIterator<Item = Value>) {
        self.clauses.push(clause.into());
        self.params.extend(values);
    }
    pub fn where_sql(&self) -> String {
        self.clauses.iter().map(|c| format!("({c})")).collect::<Vec<_>>().join(" AND ")
    }
    pub fn visible(user: &User) -> Sql {
        let mut s = Sql::default();
        s.add(
            "p.visibility='shared' OR p.owner_id=? OR ?",
            [Value::from(user.id), Value::from(i64::from(user.is_admin))],
        );
        s
    }
}

fn text(s: impl Into<String>) -> Value {
    Value::Text(s.into())
}

fn like(s: &str) -> String {
    s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

fn number(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse().ok()
}

fn key_clause(sql: &mut Sql, keys: &[(u8, Option<bool>)]) {
    let mut parts = Vec::new();
    let mut values = Vec::new();
    for (note, minor) in keys {
        match minor {
            Some(m) => {
                // Une note seule (kick, 808…) convient aux deux modes.
                parts.push("(s.key_note=? AND (s.key_mode=? OR s.key_mode IS NULL))");
                values.push(Value::from(i64::from(*note)));
                values.push(text(if *m { "min" } else { "maj" }));
            }
            None => {
                parts.push("s.key_note=?");
                values.push(Value::from(i64::from(*note)));
            }
        }
    }
    sql.add(parts.join(" OR "), values);
}

fn bpm_clause(sql: &mut Sql, min: f64, max: f64, double: bool) {
    let factors: &[f64] = if double { &[1.0, 0.5, 2.0] } else { &[1.0] };
    let parts = vec!["s.bpm BETWEEN ? AND ?"; factors.len()].join(" OR ");
    let values = factors
        .iter()
        .flat_map(|f| [Value::Real(min * f - 0.05), Value::Real(max * f + 0.05)])
        .collect::<Vec<_>>();
    sql.add(parts, values);
}

/// Trois caractères ASCII présents dans un terme suffisent à réduire les candidats via FTS5.
/// Le LIKE d'origine vérifie ensuite le terme entier et conserve exactement ses résultats.
fn indexed_fragment(term: &str) -> Option<String> {
    term.as_bytes()
        .windows(3)
        .find(|window| window.iter().all(u8::is_ascii_alphanumeric))
        .map(|window| String::from_utf8_lossy(window).into_owned())
}

/// Mots libres, "expression exacte", -exclusion, et préfixes key: bpm: pack: tag: genre: cat: type: ext: vst:
fn free_text(sql: &mut Sql, q: &str) {
    let mut words = Vec::new();
    for (i, chunk) in q.split('"').enumerate() {
        if i % 2 == 1 {
            words.push(chunk.to_string());
        } else {
            words.extend(chunk.split_whitespace().map(str::to_string));
        }
    }
    const ANY: &str = "s.rel_path LIKE ? ESCAPE '\\' OR p.name LIKE ? ESCAPE '\\' OR s.tags LIKE ? ESCAPE '\\'
        OR s.category LIKE ? ESCAPE '\\' OR IFNULL(u.username,'') LIKE ? ESCAPE '\\' OR s.plugins LIKE ? ESCAPE '\\'
        OR p.genre LIKE ? ESCAPE '\\' OR s.genre LIKE ? ESCAPE '\\'";
    for word in words.iter().filter(|w| !w.is_empty()) {
        let (negate, word) = match word.strip_prefix('-') {
            Some(w) if !w.is_empty() => (true, w),
            _ => (false, word.as_str()),
        };
        let mut part = Sql::default();
        let field = word.split_once(':').filter(|(_, v)| !v.is_empty());
        let indexed_term = if negate {
            None
        } else {
            match field {
                Some((name, value)) if ["pack", "name", "tag", "genre", "vst", "user"]
                    .contains(&name.to_ascii_lowercase().as_str()) => Some(value),
                Some((name, _)) if ["key", "bpm", "cat", "type", "ext"]
                    .contains(&name.to_ascii_lowercase().as_str()) => None,
                _ => Some(word),
            }
        };
        match field.map(|(f, v)| (f.to_ascii_lowercase(), v)) {
            Some((f, v)) if f == "key" => match meta::parse_user_key(v) {
                Some(k) => key_clause(&mut part, &[k]),
                None => part.add("0", []),
            },
            Some((f, v)) if f == "bpm" => {
                let (a, b) = v.split_once('-').unwrap_or((v, v));
                match (number(a), number(b)) {
                    (Some(a), Some(b)) => bpm_clause(&mut part, a, b, false),
                    _ => part.add("0", []),
                }
            }
            Some((f, v)) if f == "pack" => part.add("p.name LIKE ? ESCAPE '\\'", [text(format!("%{}%", like(v)))]),
            Some((f, v)) if f == "name" => part.add("s.name LIKE ? ESCAPE '\\'", [text(format!("%{}%", like(v)))]),
            Some((f, v)) if f == "tag" => part.add("s.tags LIKE ? ESCAPE '\\'", [text(format!("%{}%", like(v)))]),
            Some((f, v)) if f == "genre" => part.add(format!("{GENRE} LIKE ? ESCAPE '\\'"), [text(format!("%{}%", like(v)))]),
            Some((f, v)) if f == "cat" => part.add("s.category=?", [text(v.to_lowercase())]),
            Some((f, v)) if f == "vst" => part.add("s.plugins LIKE ? ESCAPE '\\'", [text(format!("%{}%", like(v)))]),
            Some((f, v)) if f == "type" => part.add("s.kind=?", [text(v.to_lowercase())]),
            Some((f, v)) if f == "ext" => part.add("s.ext=?", [text(v.to_lowercase())]),
            Some((f, v)) if f == "user" => part.add("u.username LIKE ? ESCAPE '\\'", [text(format!("%{}%", like(v)))]),
            _ => {
                let pattern = format!("%{}%", like(word));
                part.add(ANY, std::iter::repeat_n(text(pattern), 8));
            }
        }
        if let Some(fragment) = indexed_term.and_then(indexed_fragment) {
            part.add(
                "s.id IN (SELECT rowid FROM sample_fts WHERE sample_fts MATCH ?)",
                [text(format!("\"{fragment}\""))],
            );
        }
        let clause = part.where_sql();
        let clause = if negate { format!("NOT IFNULL(({clause}),0)") } else { clause };
        sql.add(clause, part.params);
    }
}

pub fn build(user: &User, f: &Filter) -> Sql {
    let mut sql = Sql::visible(user);
    free_text(&mut sql, &f.q);

    if let Some((note, mode)) = meta::parse_user_key(&f.key) {
        let mode = match f.mode.as_str() {
            "min" => Some(true),
            "maj" => Some(false),
            _ => mode,
        };
        match (f.compatible == "1", mode) {
            (true, Some(m)) => {
                let keys: Vec<_> =
                    meta::compatible_keys(note, m).iter().map(|k| (k.0, Some(k.1))).collect();
                key_clause(&mut sql, &keys);
            }
            _ => key_clause(&mut sql, &[(note, mode)]),
        }
    } else if f.mode == "min" || f.mode == "maj" {
        sql.add("s.key_mode=?", [text(f.mode.clone())]);
    }

    let (min, max) = (number(&f.bpm_min), number(&f.bpm_max));
    if min.is_some() || max.is_some() {
        bpm_clause(&mut sql, min.unwrap_or(0.0), max.unwrap_or(999.0), f.bpm_double == "1");
    }
    for (value, column) in [(&f.kind, "s.kind"), (&f.category, "s.category"), (&f.ext, "s.ext"), (&f.family, "s.family")] {
        if !value.is_empty() {
            sql.add(format!("{column}=?"), [text(value.clone())]);
        }
    }
    if let Ok(id) = f.pack.parse::<i64>() {
        sql.add("p.id=?", [Value::from(id)]);
    }
    if !f.tag.is_empty() {
        sql.add("s.tags LIKE ? ESCAPE '\\'", [text(format!("%,{},%", like(&f.tag)))]);
    }
    if !f.plugin.is_empty() {
        sql.add("s.plugins LIKE ? ESCAPE '\\'", [text(format!("%,{},%", like(&f.plugin)))]);
    }
    if !f.genre.is_empty() {
        sql.add(format!("','||{GENRE}||',' LIKE ? ESCAPE '\\'"), [text(format!("%,{},%", like(&f.genre)))]);
    }
    if f.root == "up" {
        sql.add("s.root='up'", []);
    }
    if let Some(v) = number(&f.dur_min) {
        sql.add("s.duration>=?", [Value::Real(v)]);
    }
    if let Some(v) = number(&f.dur_max) {
        sql.add("s.duration<=?", [Value::Real(v)]);
    }
    if let Some(folder) = &f.folder {
        if !folder.is_empty() {
            sql.add(
                "s.root='lib' AND (s.folder=? OR s.folder LIKE ? ESCAPE '\\')",
                [text(folder.clone()), text(format!("{}/%", like(folder)))],
            );
        }
    }
    if f.owner == "me" {
        sql.add("p.owner_id=?", [Value::from(user.id)]);
    }
    if f.favorite == "1" {
        sql.add(
            "EXISTS(SELECT 1 FROM favorites WHERE sample_id=s.id AND user_id=?)",
            [Value::from(user.id)],
        );
    }
    if let Ok(id) = f.collection.parse::<i64>() {
        sql.add(
            "EXISTS(SELECT 1 FROM collection_items i JOIN collections c ON c.id=i.collection_id
             WHERE i.sample_id=s.id AND c.id=? AND (c.user_id=? OR c.shared=1))",
            [Value::from(id), Value::from(user.id)],
        );
    }
    if !f.ids.is_empty() {
        let ids: Vec<Value> = f.ids.split(',').filter_map(|id| id.parse::<i64>().ok()).take(200).map(Value::from).collect();
        if ids.is_empty() {
            sql.add("0", []);
        } else {
            sql.add(format!("s.id IN ({})", vec!["?"; ids.len()].join(",")), ids);
        }
    }
    sql
}

fn list(joined: &str) -> Vec<String> {
    joined.split(',').filter(|t| !t.is_empty()).map(str::to_string).collect()
}

fn recent_order(ids: &str, dir: &str) -> String {
    let order: String = ids.split(',').filter_map(|id| id.parse::<i64>().ok()).take(200).enumerate()
        .map(|(index, id)| format!(" WHEN {id} THEN {index}")).collect();
    if order.is_empty() { return "s.id".into(); }
    format!("CASE s.id{order} ELSE 200 END {dir}, s.id")
}

fn row(r: &Row, user: &User) -> rusqlite::Result<Sample> {
    let key_note: Option<u8> = r.get(17)?;
    let key_mode: Option<String> = r.get(18)?;
    let key = key_note.map(|n| (n, key_mode.unwrap_or_default()));
    let tags: String = r.get(22)?;
    let owner_id: Option<i64> = r.get(26)?;
    Ok(Sample {
        id: r.get(0)?,
        name: r.get(1)?,
        filename: r.get(2)?,
        pack_id: r.get(3)?,
        pack: r.get(4)?,
        owner: r.get(5)?,
        root: r.get(6)?,
        rel_path: r.get(7)?,
        disk_rel_path: None,
        pack_dir: r.get(33)?,
        folder: r.get(8)?,
        ext: r.get(9)?,
        size: r.get(10)?,
        mtime: r.get(32)?,
        duration: r.get(11)?,
        sample_rate: r.get(12)?,
        channels: r.get(13)?,
        bit_depth: r.get(14)?,
        bpm: r.get(15)?,
        bpm_src: r.get(16)?,
        key: key.as_ref().map(|(n, m)| meta::key_label(*n, m)),
        key_src: r.get(19)?,
        camelot: key.as_ref().filter(|k| !k.1.is_empty()).map(|(n, m)| meta::camelot(*n, m == "min")),
        kind: r.get(20)?,
        category: r.get(21)?,
        tags: list(&tags),
        peaks: r.get::<_, Option<Vec<u8>>>(23)?.unwrap_or_default(),
        status: r.get(24)?,
        downloads: r.get(25)?,
        cover: r.get(30)?,
        genre: r.get(31)?,
        copies: 1,
        favorite: r.get(34)?,
        editable: user.may_edit(owner_id),
        family: r.get(27)?,
        plugins: list(&r.get::<_, String>(28)?),
        info: r.get(29)?,
    })
}

fn shared_relative_path(root: &str, rel: &str, pack_dir: &str, library: &FsPath) -> Option<String> {
    let path = if root == "lib" {
        FsPath::new(rel).to_path_buf()
    } else if root == "up" {
        let (_, inside) = rel.split_once('/')?;
        FsPath::new(pack_dir).strip_prefix(library).ok()?.join(inside)
    } else {
        return None;
    };
    let parts: Option<Vec<_>> = path.components().map(|part| match part {
        Component::Normal(name) => name.to_str().filter(|s| !s.is_empty() && *s != "." && *s != ".."),
        _ => None,
    }).collect();
    Some(parts?.join("/"))
}

fn add_shared_path(sample: &mut Sample, library: &FsPath) {
    sample.disk_rel_path = shared_relative_path(&sample.root, &sample.rel_path, &sample.pack_dir, library);
}

pub fn fetch(c: &Connection, user: &User, mut sql: Sql, order: &str, limit: i64, offset: i64) -> rusqlite::Result<Vec<Sample>> {
    let query = format!(
        "SELECT {COLUMNS}, EXISTS(SELECT 1 FROM favorites f WHERE f.sample_id=s.id AND f.user_id=?)
         {FROM} WHERE {} ORDER BY {order} LIMIT ? OFFSET ?",
        sql.where_sql()
    );
    sql.params.insert(0, Value::from(user.id));
    sql.params.push(Value::from(limit));
    sql.params.push(Value::from(offset));
    c.prepare(&query)?
        .query_map(params_from_iter(sql.params), |r| row(r, user))?
        .collect()
}

pub fn one(c: &Connection, user: &User, id: i64) -> Res<Sample> {
    let mut sql = Sql::visible(user);
    sql.add("s.id=?", [Value::from(id)]);
    fetch(c, user, sql, "s.id", 1, 0)?.pop().ok_or_else(not_found)
}

const SORTED_BY_INDEX: i64 = 4000;

/// Ni WAV illisible, ni fichier que le disque n'a plus.
const SHOWN: &str = "NOT (s.missing OR s.ext='wav' AND s.status=2)";

/// Un même son rangé plusieurs fois (nom, taille, durée et forme d'onde identiques) ne donne qu'une
/// ligne : le favori d'abord, puis l'exemplaire dont la tonalité est connue. Rend les exemplaires à
/// cacher et, pour ceux qui restent, leur nombre.
#[derive(Default)]
struct Copies {
    hidden: Vec<i64>,
    kept: HashMap<i64, i64>,
    groups: HashMap<i64, i64>,
}

fn twins(c: &Connection, user: &User, sql: &Sql, selective: bool) -> rusqlite::Result<Copies> {
    const SAME: &str = "PARTITION BY s.size, s.name COLLATE NOCASE, s.ext, s.duration, s.peaks";
    // Pour une recherche libre indexée, ne sonder que ses candidats ; sans terme précis,
    // grouper une fois les noms/taille/durée identiques évite de trier toutes les formes d'onde.
    let (prefix, join, condition) = if selective {
        ("", "", "AND EXISTS (
            SELECT 1 FROM samples t INDEXED BY samples_duplicate_candidates
            WHERE t.id<>s.id AND t.family='audio' AND t.peaks IS NOT NULL
              AND t.size=s.size AND t.name=s.name COLLATE NOCASE
              AND t.ext=s.ext AND t.duration IS s.duration)")
    } else {
        ("WITH possible AS MATERIALIZED (
            SELECT size,name,ext,duration FROM samples INDEXED BY samples_duplicate_candidates
            WHERE family='audio' AND peaks IS NOT NULL
            GROUP BY size,name COLLATE NOCASE,ext,duration HAVING COUNT(*)>1
         )",
         "JOIN possible d ON d.size=s.size AND d.name=s.name COLLATE NOCASE
             AND d.ext=s.ext AND d.duration IS s.duration",
         "")
    };
    let query = format!(
        "{prefix} SELECT id,n,copies,group_id FROM (SELECT s.id AS id,
            ROW_NUMBER() OVER ({SAME} ORDER BY
                EXISTS(SELECT 1 FROM favorites f WHERE f.sample_id=s.id AND f.user_id={}) DESC, s.key_note IS NULL, s.id) AS n,
            COUNT(*) OVER ({SAME}) AS copies, MIN(s.id) OVER ({SAME}) AS group_id
         {FROM} {join} WHERE {} AND s.family='audio' AND s.peaks IS NOT NULL {condition})
         WHERE copies>1",
        user.id,
        sql.where_sql()
    );
    let mut copies = Copies::default();
    let mut st = c.prepare(&query)?;
    let mut rows = st.query(params_from_iter(sql.params.iter()))?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        copies.groups.insert(id, r.get(3)?);
        if r.get::<_, i64>(1)? == 1 {
            copies.kept.insert(id, r.get(2)?);
        } else {
            copies.hidden.push(id);
        }
    }
    Ok(copies)
}

/// Même ensemble de fichiers pour la liste, le total et les effectifs des filtres.
fn matching(c: &Connection, user: &User, f: &Filter) -> rusqlite::Result<(Sql, Copies)> {
    let mut sql = build(user, f);
    sql.add(SHOWN, []);
    let mut copies = Copies::default();
    if f.pack.is_empty() && f.collection.is_empty() && f.folder.is_none() && f.ids.is_empty()
        && (f.family.is_empty() || f.family == "audio") {
        let selective = sql.clauses.iter().any(|clause| clause.contains("sample_fts MATCH"));
        copies = twins(c, user, &sql, selective)?;
    }
    Ok((sql, copies))
}

#[derive(Default)]
struct Tally {
    values: HashMap<String, i64>,
    seen: std::collections::HashSet<(String, i64)>,
    labels: HashMap<String, String>,
}

fn add_value(counts: &mut Tally, value: &str, group: Option<i64>) {
    if value.is_empty() { return; }
    if let Some(group) = group {
        if !counts.seen.insert((value.to_string(), group)) { return; }
    }
    *counts.values.entry(value.to_string()).or_default() += 1;
}

fn add_list(counts: &mut Tally, values: &str, group: Option<i64>) {
    // Un fichier peut porter plusieurs tags, mais compte une seule fois par tag.
    let mut unique = std::collections::HashSet::new();
    for value in values.split(',').filter(|v| !v.is_empty()) {
        // SQLite LIKE compare les lettres ASCII sans tenir compte de la casse.
        let key = value.to_ascii_lowercase();
        if unique.insert(key.clone()) {
            add_value(counts, &key, group);
            let label = counts.labels.entry(key).or_insert_with(|| value.to_string());
            if value < label.as_str() { *label = value.to_string(); }
        }
    }
}

fn facet_values(counts: Tally, max: Option<usize>) -> Vec<serde_json::Value> {
    let mut values: Vec<_> = counts.values.into_iter().collect();
    if let Some(max) = max {
        values.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        values.truncate(max);
    }
    values.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then_with(|| a.0.cmp(&b.0)));
    values.into_iter().map(|(value, count)| {
        let label = counts.labels.get(&value).unwrap_or(&value);
        serde_json::json!({"value":label,"count":count})
    }).collect()
}

/// Toutes les dimensions sans filtre propre partagent un seul parcours des résultats.
fn contextual_facets(c: &Connection, user: &User, f: &Filter, sql: &Sql, copies: &Copies) -> rusqlite::Result<serde_json::Value> {
    let columns = ["s.family", "s.category", "s.ext", "s.plugins", "s.tags", GENRE, "CAST(p.id AS TEXT)"];
    let names = ["families", "categories", "formats", "plugins", "tags", "genres", "packs"];
    let selected = [&f.family, &f.category, &f.ext, &f.plugin, &f.tag, &f.genre, &f.pack];
    let mut tallies: [Tally; 7] = Default::default();
    let mut stmt = c.prepare(&format!("SELECT s.id,{} {FROM} WHERE {}", columns.join(","), sql.where_sql()))?;
    let mut rows = stmt.query(params_from_iter(sql.params.iter()))?;
    let mut total = 0i64;
    while let Some(row) = rows.next()? {
        total += 1;
        let group = copies.groups.get(&row.get::<_, i64>(0)?).copied();
        for i in 0..columns.len() {
            if !selected[i].is_empty() { continue; }
            let value: String = row.get(i + 1)?;
            // Ouvrir un pack affiche chaque fichier qui s'y trouve, même ses doubles.
            let group = if i == 6 { None } else { group };
            if (3..=5).contains(&i) { add_list(&mut tallies[i], &value, group); }
            else { add_value(&mut tallies[i], &value, group); }
        }
    }
    drop(rows);
    // L'effectif d'un choix exclut uniquement ce choix, tout en gardant les autres filtres.
    // Par exemple, les onglets affichent les résultats qu'offrirait chaque type de fichier.
    for i in 0..columns.len() {
        if selected[i].is_empty() { continue; }
        let mut alternative = f.clone();
        match i {
            0 => alternative.family.clear(),
            1 => alternative.category.clear(),
            2 => alternative.ext.clear(),
            3 => alternative.plugin.clear(),
            4 => alternative.tag.clear(),
            5 => alternative.genre.clear(),
            6 => alternative.pack.clear(),
            _ => unreachable!(),
        }
        // Le choix d'un pack compte tous ses fichiers ; l'onglet Tout partage les mêmes doubles audio.
        let reuse_audio_groups = i == 0 && f.family == "audio";
        let (alternative, alternative_copies) = if i == 6 || reuse_audio_groups {
            let mut sql = build(user, &alternative);
            sql.add(SHOWN, []);
            (sql, Copies::default())
        } else { matching(c, user, &alternative)? };
        let groups = if reuse_audio_groups { &copies.groups } else { &alternative_copies.groups };
        let mut stmt = c.prepare(&format!("SELECT s.id,{} {FROM} WHERE {}", columns[i], alternative.where_sql()))?;
        let mut rows = stmt.query(params_from_iter(alternative.params.iter()))?;
        while let Some(row) = rows.next()? {
            let group = if i == 6 { None } else { groups.get(&row.get::<_, i64>(0)?).copied() };
            let value: String = row.get(1)?;
            if (3..=5).contains(&i) { add_list(&mut tallies[i], &value, group); }
            else { add_value(&mut tallies[i], &value, group); }
        }
    }
    let mut result = serde_json::Map::new();
    result.insert("total".into(), serde_json::json!(total - copies.hidden.len() as i64));
    for (i, counts) in tallies.into_iter().enumerate() {
        let limit = (3..=5).contains(&i).then_some(200);
        result.insert(names[i].into(), serde_json::json!(facet_values(counts, limit)));
    }
    Ok(serde_json::Value::Object(result))
}

pub async fn search(State(app): State<Shared>, user: User, Query(f): Query<Filter>) -> Res<Json<serde_json::Value>> {
    let library = app.library_dir();
    let dir = if f.dir == "desc" { "DESC" } else { "ASC" };
    let seed = f.seed.parse::<i64>().unwrap_or(1).rem_euclid(100_000) + 7;
    let c = app.db.lock().unwrap();
    let (mut sql, copies) = matching(&c, &user, &f)?;
    let facets = if f.facets == "1" && f.offset.unwrap_or(0) == 0 {
        Some(contextual_facets(&c, &user, &f, &sql, &copies)?)
    } else { None };
    if !copies.hidden.is_empty() {
        sql.add("s.id NOT IN (SELECT value FROM json_each(?))", [text(serde_json::json!(copies.hidden).to_string())]);
    }
    let total: i64 = if let Some(facets) = &facets { facets["total"].as_i64().unwrap_or(0) } else { c.query_row(
        &format!("SELECT COUNT(*) {FROM} WHERE {}", sql.where_sql()),
        params_from_iter(sql.params.iter()),
        |r| r.get(0),
    )? };
    // Parcourir un index trié n'est rapide que si les résultats sont nombreux ; pour une poignée,
    // il vaut mieux les trouver puis les trier. Le `+` interdit alors l'index à SQLite.
    let plus = if total > SORTED_BY_INDEX { "" } else { "+" };
    let order = match f.sort.as_str() {
        "recent" if !f.ids.is_empty() => recent_order(&f.ids, dir),
        "bpm" => format!("s.bpm IS NULL, s.bpm {dir}, s.name COLLATE NOCASE"),
        "key" => format!("s.key_note IS NULL, s.key_note {dir}, s.key_mode, s.name COLLATE NOCASE"),
        "pack" => format!("p.name COLLATE NOCASE {dir}, s.rel_path COLLATE NOCASE"),
        // Les fichiers sans catégorie ou sans plugin restent en fin de liste dans les deux sens.
        "category" => format!("s.category='autre', s.category {dir}, s.name COLLATE NOCASE"),
        "vst" => format!("s.plugins='', s.plugins COLLATE NOCASE {dir}, s.name COLLATE NOCASE"),
        "type" => format!(
            "CASE s.family WHEN 'audio' THEN 0 WHEN 'preset' THEN 1 WHEN 'midi' THEN 2 WHEN 'project' THEN 3 ELSE 4 END {dir},
             s.ext {dir}, s.name COLLATE NOCASE"
        ),
        "duration" => format!("s.duration IS NULL, s.duration {dir}, s.id"),
        "added" => format!("{plus}s.added_at {dir}, s.id {dir}"),
        "popular" => format!("s.downloads {dir}, s.name COLLATE NOCASE"),
        "random" => format!("((s.id * {seed} * 2654435761) % 1000003), s.id"),
        _ => format!("{plus}s.name COLLATE NOCASE {dir}, s.id"),
    };
    let limit = f.limit.unwrap_or(100).clamp(1, 500);
    // Deux fichiers du même nom ou du même tempo doivent garder leur ordre entre les pages.
    let order = format!("{order}, s.id");
    let mut items = fetch(&c, &user, sql, &order, limit, f.offset.unwrap_or(0).max(0))?;
    for item in &mut items {
        item.copies = copies.kept.get(&item.id).copied().unwrap_or(1);
        add_shared_path(item, &library);
    }
    Ok(Json(serde_json::json!({ "total": total, "items": items, "facets": facets })))
}

pub async fn get_one(State(app): State<Shared>, user: User, Path(id): Path<i64>) -> Res<Json<Sample>> {
    let library = app.library_dir();
    let c = app.db.lock().unwrap();
    let mut sample = one(&c, &user, id)?;
    add_shared_path(&mut sample, &library);
    Ok(Json(sample))
}

/// Valeurs d'une colonne avec leur effectif, par ordre alphabétique.
fn counts(c: &Connection, user: &User, column: &str) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut sql = Sql::visible(user);
    sql.add(SHOWN, []);
    c.prepare(&format!(
        "SELECT {column}, COUNT(*) {FROM} WHERE {} AND {column} IS NOT NULL GROUP BY 1 ORDER BY 1 COLLATE NOCASE",
        sql.where_sql()
    ))?
    .query_map(params_from_iter(sql.params), |r| {
        Ok(serde_json::json!({ "value": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)? }))
    })?
    .collect()
}

/// Effectifs d'une colonne contenant une liste ",a,b," : les 200 plus fréquents, rangés par nom.
fn list_counts(c: &Connection, user: &User, column: &str) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut sql = Sql::visible(user);
    sql.add(SHOWN, []);
    let mut found = std::collections::HashMap::<String, i64>::new();
    let mut st = c.prepare(&format!("SELECT {column} {FROM} WHERE {} AND {column}<>''", sql.where_sql()))?;
    let mut rows = st.query(params_from_iter(sql.params))?;
    while let Some(r) = rows.next()? {
        for v in list(&r.get::<_, String>(0)?) {
            *found.entry(v).or_default() += 1;
        }
    }
    let mut found: Vec<_> = found.into_iter().collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    found.truncate(200);
    found.sort_by_key(|x| x.0.to_lowercase());
    Ok(found.into_iter().map(|(value, count)| serde_json::json!({"value": value, "count": count})).collect())
}

pub async fn facets(State(app): State<Shared>, user: User) -> Res<Json<serde_json::Value>> {
    let c = app.db.lock().unwrap();
    Ok(Json(serde_json::json!({
        "families": counts(&c, &user, "s.family")?,
        "categories": counts(&c, &user, "s.category")?,
        "formats": counts(&c, &user, "s.ext")?,
        "plugins": list_counts(&c, &user, "s.plugins")?,
        "tags": list_counts(&c, &user, "s.tags")?,
        "genres": list_counts(&c, &user, GENRE)?,
    })))
}

#[derive(Deserialize)]
pub struct FolderQuery {
    #[serde(default)]
    path: String,
}

/// Navigation dans l'arborescence du dossier principal.
pub async fn folders(State(app): State<Shared>, user: User, Query(q): Query<FolderQuery>) -> Res<Json<serde_json::Value>> {
    let mut sql = Sql::visible(&user);
    sql.add("s.root='lib'", []);
    if !q.path.is_empty() {
        sql.add("s.folder LIKE ? ESCAPE '\\'", [text(format!("{}/%", like(&q.path)))]);
    }
    let c = app.db.lock().unwrap();
    // Par sous-dossier : total, samples, presets, pack et présence d'une couverture.
    let mut children = std::collections::BTreeMap::<String, (i64, i64, i64, i64, bool)>::new();
    let mut st = c.prepare(&format!(
        "SELECT s.folder, COUNT(*), SUM(s.family='audio'), SUM(s.family='preset'), p.id, p.cover<>'' {FROM} WHERE {} GROUP BY s.folder, p.id",
        sql.where_sql()
    ))?;
    let mut rows = st.query(params_from_iter(sql.params))?;
    while let Some(r) = rows.next()? {
        let folder: String = r.get(0)?;
        let rest = if q.path.is_empty() {
            folder.as_str()
        } else {
            folder.get(q.path.len() + 1..).unwrap_or("")
        };
        if let Some(name) = rest.split('/').next().filter(|n| !n.is_empty()) {
            let child = children.entry(name.to_string()).or_default();
            child.0 += r.get::<_, i64>(1)?;
            child.1 += r.get::<_, i64>(2)?;
            child.2 += r.get::<_, i64>(3)?;
            child.3 = r.get(4)?;
            child.4 = r.get(5)?;
        }
    }
    let list: Vec<_> = children
        .into_iter()
        .map(|(name, (count, samples, presets, pack, cover))| {
            let path = if q.path.is_empty() { name.clone() } else { format!("{}/{name}", q.path) };
            // Au premier niveau, le dossier est un pack : il peut montrer sa couverture.
            let cover = (q.path.is_empty() && cover).then_some(pack);
            serde_json::json!({ "name": name, "path": path, "count": count, "samples": samples, "presets": presets, "cover": cover })
        })
        .collect();
    Ok(Json(serde_json::json!(list)))
}

#[cfg(test)]
mod tests {
    use super::{build, contextual_facets, fetch, matching, recent_order, shared_relative_path, twins, Filter, Sql};
    use crate::{auth::User, db};
    use std::path::Path;

    #[test]
    fn imported_sample_uses_its_real_path_on_the_shared_disk() {
        let library = std::env::temp_dir().join("SamplePacks");
        let imported = library.join("Neon Kit");
        let outside = std::env::temp_dir().join("other-store");
        assert_eq!(shared_relative_path("up", "42/Kicks/Kick.wav", imported.to_str().unwrap(), &library),
            Some("Neon Kit/Kicks/Kick.wav".into()));
        assert_eq!(shared_relative_path("lib", "Drums/Kick.wav", "", &library), Some("Drums/Kick.wav".into()));
        assert_eq!(shared_relative_path("up", "42/Kick.wav", outside.to_str().unwrap(), &library), None);
        assert_eq!(shared_relative_path("up", "42/../secret.wav", imported.to_str().unwrap(), &library), None);
    }

    #[test]
    fn indexed_search_tracks_sample_pack_and_owner_edits() {
        let c = db::open(Path::new(":memory:")).unwrap();
        c.execute_batch(
            "INSERT INTO users(id,username,pass_hash,created_at) VALUES(1,'Producer','x',0);
             INSERT INTO packs(id,source,name,owner_id,created_at) VALUES(1,'lib','Noir Pack',1,0);
             INSERT INTO samples(id,pack_id,root,rel_path,folder,filename,name,ext,size,mtime,added_at)
               VALUES(1,1,'lib','Noir/Kick.wav','Noir','Kick.wav','Kick','wav',100,0,0),
                     (2,1,'lib','Noir/Bass.wav','Noir','Bass.wav','Bass','wav',200,0,0);",
        ).unwrap();
        let user = User { id: 1, is_admin: true, ..User::default() };
        let find = |q: &str| {
            let f = Filter { q: q.to_string(), ..Filter::default() };
            fetch(&c, &user, build(&user, &f), "s.id", 20, 0).unwrap()
                .into_iter().map(|sample| sample.id).collect::<Vec<_>>()
        };

        assert_eq!(find("kick"), vec![1]);
        assert_eq!(find("ki"), vec![1]);
        assert_eq!(find("pack:noir"), vec![1, 2]);
        c.execute("UPDATE samples SET tags=',analog,' WHERE id=2", []).unwrap();
        assert_eq!(find("tag:analog"), vec![2]);
        c.execute("UPDATE packs SET name='Neon Pack',genre='House' WHERE id=1", []).unwrap();
        assert_eq!(find("pack:neon"), vec![1, 2]);
        assert_eq!(find("genre:house"), vec![1, 2]);
        c.execute("UPDATE users SET username='Beatmaker' WHERE id=1", []).unwrap();
        assert_eq!(find("user:beatmaker"), vec![1, 2]);
        assert_eq!(find("bass -kick"), vec![2]);
        c.execute("DELETE FROM samples WHERE id=1", []).unwrap();
        assert!(find("kick").is_empty());
    }

    #[test]
    fn duplicate_candidates_keep_the_favorite_and_check_waveforms() {
        let c = db::open(Path::new(":memory:")).unwrap();
        c.execute_batch(
            "INSERT INTO users(id,username,pass_hash,created_at) VALUES(1,'Producer','x',0);
             INSERT INTO packs(id,source,name,created_at) VALUES(1,'lib','Noir',0);
             INSERT INTO samples(id,pack_id,root,rel_path,folder,filename,name,ext,size,mtime,added_at,duration,peaks)
               VALUES(1,1,'lib','Noir/one.wav','Noir','one.wav','Kick','wav',100,0,0,1.0,X'0102'),
                     (2,1,'lib','Noir/two.wav','Noir','two.wav','kick','wav',100,0,0,1.0,X'0102'),
                     (3,1,'lib','Noir/three.wav','Noir','three.wav','Kick','wav',100,0,0,1.0,X'0304'),
                     (4,1,'lib','Noir/four.wav','Noir','four.wav','Snare','wav',120,0,0,1.0,X'0102');
             INSERT INTO favorites(user_id,sample_id) VALUES(1,2);",
        ).unwrap();
        let user = User { id: 1, is_admin: true, ..User::default() };
        for selective in [false, true] {
            let sql = if selective {
                build(&user, &Filter { q: "name:kick".into(), ..Filter::default() })
            } else {
                Sql::visible(&user)
            };
            let copies = twins(&c, &user, &sql, selective).unwrap();
            assert_eq!(copies.hidden, vec![1]);
            assert_eq!(copies.kept.get(&2), Some(&2));
            assert_eq!(copies.kept.len(), 1);
            assert_eq!(copies.groups.get(&1), copies.groups.get(&2));
        }
    }

    #[test]
    fn contextual_counts_follow_scope_filters_and_duplicate_groups() {
        let c = db::open(Path::new(":memory:")).unwrap();
        c.execute_batch(
            "INSERT INTO users(id,username,pass_hash,created_at) VALUES(1,'Producer','x',0),(2,'Other','x',0);
             INSERT INTO packs(id,source,name,owner_id,visibility,created_at) VALUES(1,'lib','Public',1,'shared',0),(2,'up','Private',2,'private',0);
             INSERT INTO samples(id,pack_id,root,rel_path,folder,filename,name,ext,size,mtime,added_at,family,category,tags,duration,peaks)
               VALUES(1,1,'lib','Public/one.wav','Public','one.wav','Kick','wav',100,0,0,'audio','kick',',drums,',1.0,X'0102'),
                     (2,1,'lib','Public/two.wav','Public','two.wav','Kick','wav',100,0,0,'audio','snare',',drums,',1.0,X'0102'),
                     (3,1,'lib','Public/three.mid','Public','three.mid','Kick','mid',120,0,0,'midi','kick',',drums,',1.0,NULL),
                     (4,1,'lib','Public/four.wav','Public','four.wav','Another kick','wav',150,0,0,'audio','kick',',drums,',1.0,X'0304'),
                     (5,2,'up','2/five.wav','Private','five.wav','Private kick','wav',200,0,0,'audio','kick',',drums,',1.0,X'0506'),
                     (6,1,'lib','Public/six.wav','Public','six.wav','Snare','wav',210,0,0,'audio','snare',',drums,',1.0,X'0708');
             INSERT INTO favorites(user_id,sample_id) VALUES(1,1),(1,3),(1,4);",
        ).unwrap();
        let user = User { id: 1, ..User::default() };
        let facets = |f: &Filter| {
            let (sql, copies) = matching(&c, &user, f).unwrap();
            contextual_facets(&c, &user, f, &sql, &copies).unwrap()
        };
        let count = |json: &serde_json::Value, field: &str, value: &str| {
            json[field].as_array().unwrap().iter().find(|x| x["value"] == value)
                .and_then(|x| x["count"].as_i64()).unwrap_or(0)
        };
        let f = Filter { family:"audio".into(), category:"kick".into(), ids:"4,2,1,3".into(), ..Filter::default() };
        let found = facets(&f);
        assert_eq!(found["total"], 2);
        assert_eq!(count(&found,"families","audio"),2);
        assert_eq!(count(&found,"families","midi"),1);
        assert_eq!(count(&found,"categories","kick"),2);
        assert_eq!(count(&found,"categories","snare"),1);
        let f = Filter { ids:String::new(), ..f };
        let found = facets(&f);
        assert_eq!(found["total"], 2);
        assert_eq!(count(&found,"categories","snare"),2);
        assert_eq!(count(&found,"packs","2"),0);
        let found = facets(&Filter { favorite:"1".into(), ..f.clone() });
        assert_eq!(found["total"],2);
        assert_eq!(count(&found,"families","midi"),1);
        assert_eq!(count(&found,"categories","snare"),0);
        let order = recent_order("4,2,1,3", "ASC");
        let sql = build(&user, &Filter { ids:"4,2,1,3".into(), ..Filter::default() });
        let ids: Vec<_> = fetch(&c, &user, sql, &order, 2, 0).unwrap().into_iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![4,2]);
    }
}
