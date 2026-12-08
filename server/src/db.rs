use crate::meta;
use rusqlite::{params, Connection};
use std::path::Path;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS users(
  id INTEGER PRIMARY KEY, username TEXT NOT NULL UNIQUE COLLATE NOCASE,
  pass_hash TEXT NOT NULL, is_admin INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sessions(
  token TEXT PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE, expires INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS avatars(
  user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
  mime TEXT NOT NULL, data BLOB NOT NULL, version TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS packs(
  id INTEGER PRIMARY KEY AUTOINCREMENT, source TEXT NOT NULL, name TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '', genre TEXT NOT NULL DEFAULT '',
  owner_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
  visibility TEXT NOT NULL DEFAULT 'shared', created_at INTEGER NOT NULL);
CREATE UNIQUE INDEX IF NOT EXISTS packs_lib ON packs(name) WHERE source='lib';
CREATE TABLE IF NOT EXISTS pack_sources(
  pack_id INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
  name TEXT NOT NULL, size INTEGER NOT NULL, PRIMARY KEY(pack_id, name, size));
CREATE TABLE IF NOT EXISTS samples(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  pack_id INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
  root TEXT NOT NULL, rel_path TEXT NOT NULL, folder TEXT NOT NULL,
  filename TEXT NOT NULL, name TEXT NOT NULL, ext TEXT NOT NULL,
  size INTEGER NOT NULL, mtime INTEGER NOT NULL,
  duration REAL, sample_rate INTEGER, channels INTEGER, bit_depth INTEGER,
  bpm REAL, bpm_src TEXT, key_note INTEGER, key_mode TEXT, key_src TEXT,
  kind TEXT, kind_src TEXT, category TEXT NOT NULL DEFAULT 'autre', category_src TEXT,
  tags TEXT NOT NULL DEFAULT '', tags_src TEXT, peaks BLOB,
  status INTEGER NOT NULL DEFAULT 0, downloads INTEGER NOT NULL DEFAULT 0, added_at INTEGER NOT NULL,
  UNIQUE(root, rel_path));
CREATE INDEX IF NOT EXISTS samples_pack ON samples(pack_id);
CREATE INDEX IF NOT EXISTS samples_bpm ON samples(bpm);
CREATE INDEX IF NOT EXISTS samples_key ON samples(key_note, key_mode);
CREATE INDEX IF NOT EXISTS samples_status ON samples(status);
CREATE TABLE IF NOT EXISTS favorites(
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  sample_id INTEGER NOT NULL REFERENCES samples(id) ON DELETE CASCADE,
  PRIMARY KEY(user_id, sample_id));
CREATE TABLE IF NOT EXISTS collections(
  id INTEGER PRIMARY KEY AUTOINCREMENT, user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL, shared INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS collection_items(
  collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
  sample_id INTEGER NOT NULL REFERENCES samples(id) ON DELETE CASCADE,
  added_at INTEGER NOT NULL, PRIMARY KEY(collection_id, sample_id));
CREATE TABLE IF NOT EXISTS project_meta(
  sample_id INTEGER PRIMARY KEY REFERENCES samples(id) ON DELETE CASCADE,
  artist TEXT NOT NULL DEFAULT '', state TEXT NOT NULL DEFAULT '',
  updated_by INTEGER REFERENCES users(id) ON DELETE SET NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS saved_searches(
  id INTEGER PRIMARY KEY AUTOINCREMENT, user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL, query TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS wanted(
  id INTEGER PRIMARY KEY AUTOINCREMENT, user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL, link TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS wanted_user ON wanted(user_id);
CREATE TABLE IF NOT EXISTS invites(
  id INTEGER PRIMARY KEY AUTOINCREMENT, code TEXT NOT NULL UNIQUE, role TEXT NOT NULL,
  uses INTEGER NOT NULL, expires INTEGER NOT NULL DEFAULT 0, note TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS audit(
  id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, user_id INTEGER, username TEXT NOT NULL DEFAULT '',
  action TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '', ip TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS audit_at ON audit(at);
CREATE TABLE IF NOT EXISTS vendors(
  id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  aliases TEXT NOT NULL DEFAULT '', website TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '');
";

pub fn open(path: &Path) -> anyhow::Result<Connection> {
    let c = Connection::open(path)?;
    c.pragma_update(None, "journal_mode", "WAL")?;
    c.pragma_update(None, "foreign_keys", true)?;
    c.execute_batch(SCHEMA)?;
    migrate(&c)?;
    Ok(c)
}

/// Colonnes ajoutées après la première version : les bases existantes les reçoivent ici.
fn migrate(c: &Connection) -> rusqlite::Result<()> {
    for (table, column, definition) in [
        ("samples", "family", "TEXT NOT NULL DEFAULT 'audio'"),
        ("samples", "plugins", "TEXT NOT NULL DEFAULT ''"),
        ("samples", "plugins_src", "TEXT"),
        ("samples", "info", "TEXT NOT NULL DEFAULT ''"),
        ("packs", "vendor", "TEXT NOT NULL DEFAULT ''"),
        ("packs", "cover", "TEXT NOT NULL DEFAULT ''"),
        ("samples", "artist", "TEXT NOT NULL DEFAULT ''"),
        ("samples", "added_by", "INTEGER"),
        ("samples", "genre", "TEXT NOT NULL DEFAULT ''"),
        // 0 : l'original se lit ; 1 : écoute convertie ; 2 : original illisible, la copie réparée le remplace.
        ("samples", "playable", "INTEGER NOT NULL DEFAULT 0"),
        // Le disque ne l'a plus : masqué des recherches jusqu'à son retour.
        ("samples", "missing", "INTEGER NOT NULL DEFAULT 0"),
        // Dossier d'un pack importé ; vide : données internes du serveur.
        ("packs", "dir", "TEXT NOT NULL DEFAULT ''"),
        ("wanted", "claimed_by", "INTEGER REFERENCES users(id) ON DELETE SET NULL"),
        ("users", "role", "TEXT NOT NULL DEFAULT ''"),
        ("users", "disabled", "INTEGER NOT NULL DEFAULT 0"),
        ("users", "pending", "INTEGER NOT NULL DEFAULT 0"),
        ("users", "last_seen", "INTEGER NOT NULL DEFAULT 0"),
        // 0 : la place par défaut ; -1 : sans limite.
        ("users", "quota_mb", "INTEGER NOT NULL DEFAULT 0"),
        ("users", "grants", "TEXT NOT NULL DEFAULT ''"),
        ("users", "denies", "TEXT NOT NULL DEFAULT ''"),
        ("users", "note", "TEXT NOT NULL DEFAULT ''"),
        ("sessions", "kind", "TEXT NOT NULL DEFAULT 'web'"),
        ("sessions", "created_at", "INTEGER NOT NULL DEFAULT 0"),
        ("sessions", "last_seen", "INTEGER NOT NULL DEFAULT 0"),
        ("sessions", "ip", "TEXT NOT NULL DEFAULT ''"),
        ("sessions", "agent", "TEXT NOT NULL DEFAULT ''"),
    ] {
        let present: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",
            [table, column],
            |r| r.get(0),
        )?;
        if !present {
            c.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"), [])?;
            if column == "artist" {
                // Les projets déjà indexés sont relus pour récupérer leur auteur.
                c.execute("UPDATE samples SET status=0 WHERE family='project'", [])?;
            }
            if column == "genre" && table == "samples" {
                fill_genres(c, None)?;
            }
            if column == "kind" {
                // Seules les sessions de l'application Windows durent plus de 30 jours.
                c.execute("UPDATE sessions SET kind='device' WHERE expires>?1", [now() + 31 * 86_400])?;
            }
        }
    }
    c.execute("CREATE INDEX IF NOT EXISTS samples_family ON samples(family)", [])?;
    // pack_id accompagne chaque index : la visibilité se vérifie sans relire la ligne du fichier.
    c.execute_batch(
        "CREATE INDEX IF NOT EXISTS samples_by_name ON samples(name COLLATE NOCASE, pack_id);
         CREATE INDEX IF NOT EXISTS samples_by_added ON samples(added_at, pack_id);
         CREATE INDEX IF NOT EXISTS samples_by_category ON samples(category, name COLLATE NOCASE, pack_id);
         CREATE INDEX IF NOT EXISTS samples_by_ext ON samples(ext, pack_id);
         CREATE INDEX IF NOT EXISTS samples_by_kind ON samples(kind, name COLLATE NOCASE, pack_id);
         CREATE INDEX IF NOT EXISTS samples_by_folder ON samples(root, folder, pack_id);
         CREATE INDEX IF NOT EXISTS samples_by_duration ON samples(duration, pack_id);
         CREATE INDEX IF NOT EXISTS samples_duplicate_candidates
           ON samples(size, name COLLATE NOCASE, ext, duration)
           WHERE family='audio' AND peaks IS NOT NULL;
         CREATE INDEX IF NOT EXISTS samples_by_pack_genre ON samples(pack_id, genre);
         CREATE INDEX IF NOT EXISTS samples_by_pack_total ON samples(pack_id, family, size);",
    )?;
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        // Les ZIP déjà indexés sont relus : ceux qui sont des projets FL zippés rejoignent les projets.
        c.execute("UPDATE samples SET status=0 WHERE ext='zip'", [])?;
        c.pragma_update(None, "user_version", 1)?;
    }
    if version < 2 {
        resort(c)?;
        c.pragma_update(None, "user_version", 2)?;
    }
    if version < 3 {
        // Les tonalités trouvées à l'écoute sont recherchées à nouveau, one-shots et kicks compris,
        // et les WAV jugés illisibles ont une seconde chance avant d'être masqués.
        c.execute_batch(
            "UPDATE samples SET key_note=NULL, key_mode=NULL, key_src=NULL WHERE key_src='audio';
             UPDATE samples SET status=0 WHERE family='audio' AND (status=1 AND key_note IS NULL OR status=2 AND ext='wav');",
        )?;
        c.pragma_update(None, "user_version", 3)?;
    }
    if version < 4 {
        install_search_index(c)?;
        c.pragma_update(None, "user_version", 4)?;
    }
    Ok(())
}

/// Index des fragments de noms, chemins et métadonnées utilisés par la recherche libre.
/// Les triggers gardent également les noms de pack et d'utilisateur à jour sans nouveau scan.
fn install_search_index(c: &Connection) -> rusqlite::Result<()> {
    const SOURCE: &str = "FROM samples s JOIN packs p ON p.id=s.pack_id LEFT JOIN users u ON u.id=p.owner_id";
    const BODY: &str = "s.rel_path||char(10)||s.name||char(10)||s.tags||char(10)||s.category||char(10)||
        s.plugins||char(10)||s.genre||char(10)||p.name||char(10)||p.genre||char(10)||IFNULL(u.username,'')";
    let tx = c.unchecked_transaction()?;
    tx.execute_batch(&format!(
        "CREATE VIRTUAL TABLE IF NOT EXISTS sample_fts USING fts5(body, tokenize='trigram', detail='none');
         CREATE TRIGGER IF NOT EXISTS sample_fts_insert AFTER INSERT ON samples BEGIN
           INSERT INTO sample_fts(rowid,body) SELECT s.id,{BODY} {SOURCE} WHERE s.id=new.id;
         END;
         CREATE TRIGGER IF NOT EXISTS sample_fts_update
           AFTER UPDATE OF pack_id,rel_path,name,tags,category,plugins,genre ON samples BEGIN
           DELETE FROM sample_fts WHERE rowid=old.id;
           INSERT INTO sample_fts(rowid,body) SELECT s.id,{BODY} {SOURCE} WHERE s.id=new.id;
         END;
         CREATE TRIGGER IF NOT EXISTS sample_fts_delete AFTER DELETE ON samples BEGIN
           DELETE FROM sample_fts WHERE rowid=old.id;
         END;
         CREATE TRIGGER IF NOT EXISTS sample_fts_pack
           AFTER UPDATE OF name,genre,owner_id ON packs BEGIN
           DELETE FROM sample_fts WHERE rowid IN (SELECT id FROM samples WHERE pack_id=new.id);
           INSERT INTO sample_fts(rowid,body) SELECT s.id,{BODY} {SOURCE} WHERE s.pack_id=new.id;
         END;
         CREATE TRIGGER IF NOT EXISTS sample_fts_user AFTER UPDATE OF username ON users BEGIN
           DELETE FROM sample_fts WHERE rowid IN (
             SELECT s.id FROM samples s JOIN packs p ON p.id=s.pack_id WHERE p.owner_id=new.id);
           INSERT INTO sample_fts(rowid,body) SELECT s.id,{BODY} {SOURCE} WHERE p.owner_id=new.id;
         END;"
    ))?;
    // Reprend aussi une migration interrompue ; la transaction rend l'index complet ou absent.
    tx.execute("DELETE FROM sample_fts", [])?;
    tx.execute(&format!("INSERT INTO sample_fts(rowid,body) SELECT s.id,{BODY} {SOURCE}"), [])?;
    tx.commit()
}

/// Reclasse les fichiers déjà indexés d'après leurs noms ; les corrections à la main restent.
fn resort(c: &Connection) -> rusqlite::Result<()> {
    type Row = (i64, String, String, String, Option<f64>);
    let files: Vec<Row> = c
        .prepare("SELECT s.id,p.name,s.rel_path,s.family,s.duration FROM samples s JOIN packs p ON p.id=s.pack_id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<Result<_, _>>()?;
    let tx = c.unchecked_transaction()?;
    for (id, pack, rel, family, duration) in files {
        let m = meta::parse(&meta::sorting_path(&pack, &rel));
        let audio = family == "audio";
        let named = m.kind.filter(|_| audio);
        let kind = named.or_else(|| duration.filter(|_| audio).map(|d| meta::kind_from_duration(d, m.category)));
        let source = kind.map(|_| if named.is_some() { "file" } else { "audio" });
        let tags = if m.tags.is_empty() { String::new() } else { format!(",{},", m.tags.join(",")) };
        tx.execute(
            "UPDATE samples SET
                category=CASE WHEN category_src='user' THEN category ELSE ?2 END,
                kind=CASE WHEN kind_src='user' THEN kind ELSE ?3 END,
                kind_src=CASE WHEN kind_src='user' THEN kind_src ELSE ?4 END,
                tags=CASE WHEN tags_src='user' THEN tags ELSE ?5 END
             WHERE id=?1",
            params![id, m.category, kind, source, tags],
        )?;
    }
    tx.commit()
}

/// Déduit le genre des fichiers déjà indexés, d'un pack ou de tous.
pub fn fill_genres(c: &Connection, pack: Option<i64>) -> rusqlite::Result<()> {
    let files: Vec<(i64, String, String, String)> = c
        .prepare("SELECT s.id,p.name,s.rel_path,p.genre FROM samples s JOIN packs p ON p.id=s.pack_id WHERE ?1 IS NULL OR p.id=?1")?
        .query_map([pack], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let tx = c.unchecked_transaction()?;
    for (id, name, rel, typed) in files {
        let inner = rel.split_once('/').map_or(rel.as_str(), |x| x.1);
        tx.execute("UPDATE samples SET genre=?2 WHERE id=?1", params![id, meta::sample_genre(&name, &typed, inner)])?;
    }
    tx.commit()
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
