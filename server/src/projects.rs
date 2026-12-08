//! Projets : artiste et état d'avancement.

use crate::auth::User;
use crate::db::now;
use crate::error::{bad, Res};
use crate::search::{self, Sql};
use crate::Shared;
use axum::extract::State;
use axum::Json;
use rusqlite::{params, params_from_iter, Connection};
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

/// Dossiers qui mènent au fichier, du plus lointain au plus proche.
fn folders<'a>(root: &str, pack: &'a str, rel: &'a str) -> Vec<&'a str> {
    let mut dirs: Vec<&str> = rel.split('/').collect();
    dirs.pop();
    // Pour un pack importé, le premier niveau est son identifiant : le nom du pack le remplace.
    if root == "up" {
        match dirs.first_mut() {
            Some(first) => *first = pack,
            None => dirs.push(pack),
        }
    }
    dirs
}

/// État déduit des dossiers du projet, le plus proche du fichier l'emportant.
fn folder_state(root: &str, pack: &str, rel: &str) -> Option<&'static str> {
    folders(root, pack, rel).into_iter().rev().find_map(state_of)
}

fn accounts(c: &Connection) -> rusqlite::Result<Vec<String>> {
    c.prepare("SELECT username FROM users ORDER BY username COLLATE NOCASE")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// Le compte que désigne ce nom, à la casse, aux accents et à la ponctuation près.
fn account<'a>(accounts: &'a [String], name: &str) -> Option<&'a str> {
    let key = |s: &str| plain(s).split_whitespace().collect::<Vec<_>>().join(" ");
    let wanted = key(name);
    if wanted.is_empty() {
        return None;
    }
    accounts.iter().find(|a| key(a) == wanted).map(String::as_str)
}

/// Le compte désigné à l'import (« Projets de »), tel que le serveur l'écrit.
pub fn named_account(c: &Connection, name: &str) -> rusqlite::Result<Option<String>> {
    Ok(account(&accounts(c)?, name).map(str::to_string))
}

/// Classe au nom de `artist` un fichier envoyé pour cette personne : un projet, ou une archive qui
/// en contient un et compte alors comme projet. Les autres fichiers ne changent pas.
pub fn give(c: &Connection, by: i64, artist: &str, root: &str, rel: &str, file: &std::path::Path) -> rusqlite::Result<()> {
    if crate::unpack::holds_project(file) {
        c.execute("UPDATE samples SET family='project' WHERE root=?1 AND rel_path=?2 AND family='archive'", params![root, rel])?;
    }
    c.execute(
        "INSERT INTO project_meta(sample_id,artist,state,updated_by,updated_at)
         SELECT id,?3,'',?4,?5 FROM samples WHERE root=?1 AND rel_path=?2 AND family='project'
         ON CONFLICT(sample_id) DO UPDATE SET artist=?3, updated_by=?4, updated_at=?5",
        params![root, rel, artist, by, now()],
    )?;
    Ok(())
}

/// Seul un compte du serveur peut être l'artiste d'un projet : choix manuel, auteur écrit dans le
/// fichier, « Pseudo - Titre », dossier à son nom, puis celui qui a envoyé le pack.
fn artist_of(accounts: &[String], s: &search::Sample, manual: &str, file: &str) -> (String, &'static str) {
    let found = account(accounts, manual)
        .map(|a| (a, "manual"))
        .or_else(|| account(accounts, file).map(|a| (a, "file")))
        .or_else(|| s.name.split_once(" - ").and_then(|(a, _)| account(accounts, a)).map(|a| (a, "name")))
        .or_else(|| folders(&s.root, &s.pack, &s.rel_path).into_iter().rev().find_map(|d| account(accounts, d)).map(|a| (a, "folder")))
        .or_else(|| s.owner.as_deref().filter(|_| s.root == "up").and_then(|o| account(accounts, o)).map(|a| (a, "owner")));
    found.map_or_else(|| (String::new(), ""), |(a, src)| (a.to_string(), src))
}

/// Un projet déplacé reçoit un nouvel identifiant : son classement manuel doit le suivre.
pub fn carry_over(c: &Connection, gone: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE OR IGNORE project_meta SET sample_id=(
            SELECT n.id FROM samples n JOIN samples o ON o.id=?1
            WHERE n.id<>o.id AND n.status=0 AND n.root=o.root AND n.family IN ('project','archive')
              AND n.filename=o.filename AND n.size=o.size AND n.mtime=o.mtime
              AND n.id NOT IN (SELECT sample_id FROM project_meta) LIMIT 1)
         WHERE sample_id=?1 AND EXISTS(
            SELECT 1 FROM samples n JOIN samples o ON o.id=?1
            WHERE n.id<>o.id AND n.status=0 AND n.root=o.root AND n.family IN ('project','archive')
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
    /// "manual", "file", "name", "folder", "owner", ou vide sans artiste.
    artist_src: &'static str,
    state: String,
    /// "manual", "folder", ou vide quand rien ne l'indique.
    state_src: &'static str,
    mtime: i64,
}

fn projects(samples: Vec<search::Sample>, mut extra: HashMap<i64, (String, String, String, i64)>, accounts: &[String]) -> Vec<Project> {
    samples
        .into_iter()
        .map(|sample| {
            let (file, manual, chosen, mtime) = extra.remove(&sample.id).unwrap_or_default();
            let (artist, artist_src) = artist_of(accounts, &sample, &manual, &file);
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
        .collect()
}

fn all(c: &Connection, user: &User) -> rusqlite::Result<Vec<Project>> {
    let mut sql = Sql::visible(user);
    sql.clauses.push("s.family='project'".into());
    let samples = search::fetch(c, user, sql, "s.name COLLATE NOCASE, s.id", 5000, 0)?;
    let extra: HashMap<i64, (String, String, String, i64)> = c
        .prepare(
            "SELECT s.id,s.artist,IFNULL(m.artist,''),IFNULL(m.state,''),s.mtime
             FROM samples s LEFT JOIN project_meta m ON m.sample_id=s.id WHERE s.family='project'",
        )?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))))?
        .collect::<Result<_, _>>()?;
    let accounts = accounts(c)?;
    Ok(projects(samples, extra, &accounts))
}

/// Les projets demandés, dans cet ordre, et le nombre de projets en cours.
pub fn recent(c: &Connection, user: &User, ids: &[i64]) -> rusqlite::Result<(Vec<Project>, usize)> {
    // L'accueil n'affiche que quelques projets. Compter les WIP avec des chemins courts
    // évite de charger toutes les fiches, leurs tags et leurs formes d'onde à chaque visite.
    let mut statement = c.prepare(
        "SELECT s.root,p.name,s.rel_path,IFNULL(m.state,'')
         FROM samples s JOIN packs p ON p.id=s.pack_id
         LEFT JOIN project_meta m ON m.sample_id=s.id
         WHERE s.family='project' AND (p.visibility='shared' OR p.owner_id=?1 OR ?2)",
    )?;
    let states = statement.query_map(params![user.id, user.is_admin], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
    })?;
    let mut wip = 0;
    for row in states {
        let (root, pack, rel, manual) = row?;
        if (manual.is_empty() && folder_state(&root, &pack, &rel) == Some("wip")) || manual == "wip" {
            wip += 1;
        }
    }
    if ids.is_empty() {
        return Ok((Vec::new(), wip));
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let mut sql = Sql::visible(user);
    sql.clauses.push("s.family='project'".into());
    sql.clauses.push(format!("s.id IN ({placeholders})"));
    sql.params.extend(ids.iter().copied().map(Into::into));
    let samples = search::fetch(c, user, sql, "s.id", ids.len() as i64, 0)?;
    let extra: HashMap<i64, (String, String, String, i64)> = c.prepare(&format!(
        "SELECT s.id,s.artist,IFNULL(m.artist,''),IFNULL(m.state,''),s.mtime
         FROM samples s LEFT JOIN project_meta m ON m.sample_id=s.id WHERE s.id IN ({placeholders})"
    ))?
    .query_map(params_from_iter(ids.iter()), |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))))?
    .collect::<Result<_, _>>()?;
    let accounts = accounts(c)?;
    let mut by_id: HashMap<i64, Project> = projects(samples, extra, &accounts)
        .into_iter().map(|p| (p.sample.id, p)).collect();
    let picked = ids.iter().filter_map(|id| by_id.remove(id)).collect();
    Ok((picked, wip))
}

pub async fn list(State(app): State<Shared>, user: User) -> Res<Json<Value>> {
    let c = app.db.lock().unwrap();
    Ok(Json(json!({ "items": all(&c, &user)?, "artists": accounts(&c)? })))
}

#[derive(Deserialize)]
pub struct Change {
    ids: Vec<i64>,
    /// Pseudo d'un compte. Vide : revenir à l'artiste détecté.
    artist: Option<String>,
    /// Vide : revenir à l'état détecté.
    state: Option<String>,
}

/// Classement partagé : tout membre autorisé qui voit un projet peut le ranger.
pub async fn update(State(app): State<Shared>, user: User, Json(change): Json<Change>) -> Res<Json<()>> {
    user.need("projects")?;
    if change.ids.is_empty() || change.ids.len() > 500 {
        return Err(bad("Sélection de 1 à 500 projets"));
    }
    if change.state.as_deref().is_some_and(|s| !s.is_empty() && !STATES.contains(&s)) {
        return Err(bad("État inconnu"));
    }
    let mut c = app.db.lock().unwrap();
    let artist = match change.artist.as_deref().map(str::trim) {
        Some(a) if !a.is_empty() => {
            Some(account(&accounts(&c)?, a).ok_or_else(|| bad("Cet artiste n'a pas de compte sur ce serveur"))?.to_string())
        }
        other => other.map(str::to_string),
    };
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
    fn only_accounts_are_artists() {
        let accounts = ["Élodie".to_string(), "DJ_Nova".to_string()];
        assert_eq!(account(&accounts, "elodie"), Some("Élodie"));
        assert_eq!(account(&accounts, " dj nova "), Some("DJ_Nova"));
        assert_eq!(account(&accounts, "Nova"), None);
        assert_eq!(account(&accounts, ""), None);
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
