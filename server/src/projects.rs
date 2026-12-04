//! Projets : artiste et état d'avancement.

use crate::auth::User;
use crate::db::now;
use crate::error::{bad, Res};
use crate::meta;
use crate::search::{self, Sql};
use crate::Shared;
use axum::extract::State;
use axum::Json;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

const STATES: [&str; 4] = ["todo", "wip", "done", "paused"];

/// Mots qui accompagnent un état dans un nom de dossier (« Projets en cours »).
const FILLERS: [&str; 15] = [
    "projet", "projets", "project", "projects", "prod", "prods", "son", "sons", "beat", "beats", "track", "tracks",
    "flp", "mes", "les",
];

fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' => 'a',
            'î' | 'ï' => 'i',
            'ô' => 'o',
            'û' | 'ù' => 'u',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect()
}

fn state_of(folder: &str) -> Option<&'static str> {
    let plain = plain(folder);
    let words: Vec<&str> = plain
        .split_whitespace()
        .skip_while(|w| w.chars().all(|c| c.is_ascii_digit()))
        .filter(|w| !FILLERS.contains(w))
        .collect();
    match words.join(" ").as_str() {
        "en cours" | "encours" | "wip" | "work in progress" | "in progress" => Some("wip"),
        "fini" | "finis" | "finie" | "finies" | "termine" | "termines" | "terminee" | "terminees" | "finished" | "done"
        | "release" | "releases" | "sorti" | "sortis" | "sortie" | "sorties" => Some("done"),
        "archive" | "archives" | "archivees" | "pause" | "en pause" | "paused" | "abandonne" | "abandonnes"
        | "en pause archives" => Some("paused"),
        _ => None,
    }
}

/// État déduit des dossiers du projet, le plus proche du fichier l'emportant.
fn folder_state(root: &str, pack: &str, rel: &str) -> Option<&'static str> {
    let mut dirs: Vec<&str> = rel.split('/').collect();
    dirs.pop();
    // Pour un pack importé, le premier niveau est son identifiant : le nom du pack le remplace.
    if root == "up" {
        match dirs.first_mut() {
            Some(first) => *first = pack,
            None => dirs.push(pack),
        }
    }
    dirs.into_iter().rev().find_map(state_of)
}

/// « Artiste - Titre » : le début du nom, s'il ressemble à un nom d'artiste.
fn artist_in_name(name: &str) -> Option<&str> {
    let artist = name.split_once(" - ")?.0.trim();
    let lower = plain(artist);
    let generic = ["template", "projet", "project", "remake", "flp", "fl studio", "untitled", "sans titre"];
    // Une année ou un numéro d'ordre (« Kit 2024 », « Kick 008 ») désigne une série, pas un artiste.
    let numbered = lower
        .split_whitespace()
        .any(|w| w.chars().all(|c| c.is_ascii_digit()) && (w.len() >= 4 || (w.len() > 1 && w.starts_with('0'))));
    let plausible = (2..=40).contains(&artist.chars().count())
        && !numbered
        && lower.split_whitespace().count() <= 4
        && artist.chars().any(char::is_alphabetic)
        && !artist.starts_with(|c: char| c.is_ascii_digit() || c == '[' || c == '(')
        && !generic.iter().any(|g| lower.contains(g))
        && state_of(artist).is_none()
        && meta::parse_user_key(artist).is_none();
    plausible.then_some(artist)
}

/// Un projet déplacé reçoit un nouvel identifiant : son classement manuel doit le suivre.
pub fn carry_over(c: &Connection, gone: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE OR IGNORE project_meta SET sample_id=(
            SELECT n.id FROM samples n JOIN samples o ON o.id=?1
            WHERE n.id<>o.id AND n.status=0 AND n.root=o.root AND n.family='project'
              AND n.filename=o.filename AND n.size=o.size AND n.mtime=o.mtime
              AND n.id NOT IN (SELECT sample_id FROM project_meta) LIMIT 1)
         WHERE sample_id=?1 AND EXISTS(
            SELECT 1 FROM samples n JOIN samples o ON o.id=?1
            WHERE n.id<>o.id AND n.status=0 AND n.root=o.root AND n.family='project'
              AND n.filename=o.filename AND n.size=o.size AND n.mtime=o.mtime
              AND n.id NOT IN (SELECT sample_id FROM project_meta))",
        [gone],
    )?;
    Ok(())
}

#[derive(Serialize)]
pub struct Project {
    #[serde(flatten)]
    sample: search::Sample,
    artist: String,
    /// "manual", "file", "name", "owner", ou vide sans artiste.
    artist_src: &'static str,
    state: String,
    /// "manual", "folder", ou vide quand rien ne l'indique.
    state_src: &'static str,
    mtime: i64,
}

fn all(c: &Connection, user: &User) -> rusqlite::Result<Vec<Project>> {
    let mut sql = Sql::visible(user);
    sql.clauses.push("s.family='project'".into());
    let samples = search::fetch(c, user, sql, "s.name COLLATE NOCASE, s.id", 5000, 0)?;
    let mut extra: HashMap<i64, (String, String, String, i64)> = c
        .prepare(
            "SELECT s.id,s.artist,IFNULL(m.artist,''),IFNULL(m.state,''),s.mtime
             FROM samples s LEFT JOIN project_meta m ON m.sample_id=s.id WHERE s.family='project'",
        )?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))))?
        .collect::<Result<_, _>>()?;
    Ok(samples
        .into_iter()
        .map(|sample| {
            let (file, manual, chosen, mtime) = extra.remove(&sample.id).unwrap_or_default();
            let (artist, artist_src) = if !manual.is_empty() {
                (manual, "manual")
            } else if !file.is_empty() {
                (file, "file")
            } else if let Some(a) = artist_in_name(&sample.name) {
                (a.to_string(), "name")
            } else if let Some(o) = sample.owner.clone().filter(|_| sample.root == "up") {
                (o, "owner")
            } else {
                (String::new(), "")
            };
            let (state, state_src) = if !chosen.is_empty() {
                (chosen, "manual")
            } else {
                match folder_state(&sample.root, &sample.pack, &sample.rel_path) {
                    Some(s) => (s.to_string(), "folder"),
                    None => ("todo".to_string(), ""),
                }
            };
            Project { sample, artist, artist_src, state, state_src, mtime }
        })
        .collect())
}

pub async fn list(State(app): State<Shared>, user: User) -> Res<Json<Value>> {
    let c = app.db.lock().unwrap();
    Ok(Json(json!({ "items": all(&c, &user)? })))
}

#[derive(Deserialize)]
pub struct Change {
    ids: Vec<i64>,
    /// Vide : revenir à l'artiste détecté.
    artist: Option<String>,
    /// Vide : revenir à l'état détecté.
    state: Option<String>,
}

/// Classement partagé : tout membre qui voit un projet peut le ranger.
pub async fn update(State(app): State<Shared>, user: User, Json(change): Json<Change>) -> Res<Json<()>> {
    if change.ids.is_empty() || change.ids.len() > 500 {
        return Err(bad("Sélection de 1 à 500 projets"));
    }
    if change.state.as_deref().is_some_and(|s| !s.is_empty() && !STATES.contains(&s)) {
        return Err(bad("État inconnu"));
    }
    let artist = change.artist.map(|a| a.trim().chars().take(80).collect::<String>());
    let mut c = app.db.lock().unwrap();
    let tx = c.transaction()?;
    for id in &change.ids {
        if search::one(&tx, &user, *id)?.family != "project" {
            return Err(bad("Ce fichier n'est pas un projet"));
        }
        tx.execute(
            "INSERT INTO project_meta(sample_id,artist,state,updated_by,updated_at)
             VALUES(?1,IFNULL(?2,''),IFNULL(?3,''),?4,?5)
             ON CONFLICT(sample_id) DO UPDATE SET artist=IFNULL(?2,artist), state=IFNULL(?3,state), updated_by=?4, updated_at=?5",
            params![id, artist, change.state, user.id, now()],
        )?;
    }
    tx.commit()?;
    Ok(Json(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_from_folders() {
        assert_eq!(folder_state("lib", "Projets", "Projets/En cours/a.flp"), Some("wip"));
        assert_eq!(folder_state("lib", "FLP finis", "FLP finis/a.flp"), Some("done"));
        assert_eq!(folder_state("lib", "P", "P/Terminés/2024/a.flp"), Some("done"));
        assert_eq!(folder_state("lib", "P", "P/Finis/02_Archivés/a.flp"), Some("paused"));
        assert_eq!(folder_state("lib", "P", "P/Projets en pause/a.flp"), Some("paused"));
        assert_eq!(folder_state("up", "WIP", "12/a.flp"), Some("wip"));
        assert_eq!(folder_state("lib", "P", "P/Drums/en cours.flp"), None);
        assert_eq!(folder_state("lib", "P", "P/Final Fantasy/a.flp"), None);
    }

    #[test]
    fn artists_from_names() {
        assert_eq!(artist_in_name("Nova - Night Drive"), Some("Nova"));
        assert_eq!(artist_in_name("140 - Night"), None);
        assert_eq!(artist_in_name("OPS 2024 Euphoric Kick 008 - Shockwave"), None);
        assert_eq!(artist_in_name("Blink 182 - Night"), Some("Blink 182"));
        assert_eq!(artist_in_name("Free FLP - Night"), None);
        assert_eq!(artist_in_name("Am - Night"), None);
        assert_eq!(artist_in_name("Night-Drive"), None);
    }

    #[test]
    fn moved_project_keeps_its_classification() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE samples(id INTEGER PRIMARY KEY, root TEXT, family TEXT, filename TEXT, size INT, mtime INT, status INT);
             CREATE TABLE project_meta(sample_id INTEGER PRIMARY KEY, state TEXT);
             INSERT INTO samples VALUES(1,'lib','project','a.flp',10,5,1),(2,'lib','project','a.flp',10,5,0),(3,'lib','project','b.flp',1,1,1);
             INSERT INTO project_meta VALUES(1,'done'),(3,'wip');",
        )
        .unwrap();
        carry_over(&c, 1).unwrap();
        carry_over(&c, 3).unwrap();
        let ids: Vec<i64> = c
            .prepare("SELECT sample_id FROM project_meta ORDER BY 1")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(ids, [2, 3]);
    }
}
