//! Chats and messages in SQLite (WAL, `synchronous=NORMAL`). Schema version lives in
//! `PRAGMA user_version`. All calls block; async code goes through [`Db::call`].

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, anyhow};
use prepstick_library::citations::Source;
use prepstick_maps::ShowPlace;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

pub const DEFAULT_TITLE: &str = "New chat";
const TITLE_CHARS: usize = 60;

pub struct Db {
    conn: Mutex<Option<Connection>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Message {
    pub id: String,
    pub role: String,
    pub content: String,
    pub sources: Vec<Source>,
    /// Places the answer found on the offline map with `find_place`.
    pub places: Vec<ShowPlace>,
    pub created_at: String,
    pub status: String,
    /// The answer self-check result. `None` for user messages, answers that did not
    /// finish, and answers saved before the self-check existed.
    pub verification: Option<Verification>,
    /// The question or answer matched a danger-list topic (`library/hazards.json`).
    pub high_risk: bool,
}

/// How the answer self-check ended for one answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verification {
    /// `verified` (a check passed), `unverified` (no attempt passed, or the check
    /// failed to run), or `off` (the self-check setting is off).
    pub status: String,
    /// Answers written in the turn, 1 to 3.
    pub attempts: u32,
}

/// What is saved once, when an answer ends.
pub struct Done<'a> {
    pub sources: &'a [Source],
    pub places: &'a [ShowPlace],
    pub verification: Option<&'a Verification>,
    pub high_risk: bool,
}

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

const MIGRATIONS: &[&str] = &[
    // 1: chats and messages.
    "CREATE TABLE chats (
        id TEXT PRIMARY KEY,
        title TEXT NOT NULL,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );
    CREATE TABLE messages (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        id TEXT NOT NULL UNIQUE,
        chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
        role TEXT NOT NULL,
        content TEXT NOT NULL,
        sources TEXT NOT NULL DEFAULT '[]',
        status TEXT NOT NULL,
        created_at TEXT NOT NULL
    );
    CREATE INDEX messages_chat ON messages(chat_id, seq);
    CREATE INDEX chats_updated ON chats(updated_at);",
    // 2: places an answer found on the map (find_place), kept like sources.
    "ALTER TABLE messages ADD COLUMN places TEXT NOT NULL DEFAULT '[]';",
    // 3: answer self-check result and the danger-list match.
    "ALTER TABLE messages ADD COLUMN verification TEXT;
     ALTER TABLE messages ADD COLUMN attempts INTEGER;
     ALTER TABLE messages ADD COLUMN high_risk INTEGER NOT NULL DEFAULT 0;",
    // 4: notes.
    "CREATE TABLE notes (
        id TEXT PRIMARY KEY,
        title TEXT NOT NULL,
        body TEXT NOT NULL,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );
    CREATE INDEX notes_updated ON notes(updated_at);",
];

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        }
        let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            tracing::warn!("SQLite journal mode is {mode}, not WAL");
        }
        conn.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")?;
        migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(Some(conn)),
        })
    }

    /// Run `f` on the connection (blocking).
    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> anyhow::Result<T> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| anyhow!("database lock poisoned"))?;
        let conn = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database is closed"))?;
        Ok(f(conn)?)
    }

    /// Run `f` on a blocking thread.
    pub async fn call<T, F>(self: &Arc<Self>, f: F) -> anyhow::Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> rusqlite::Result<T> + Send + 'static,
    {
        let db = Arc::clone(self);
        tokio::task::spawn_blocking(move || db.with(f)).await?
    }

    /// Checkpoint the WAL into the main file and close. Later calls fail.
    pub fn close(&self) -> anyhow::Result<()> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| anyhow!("database lock poisoned"))?;
        if let Some(conn) = guard.take() {
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            conn.close().map_err(|(_, e)| e)?;
        }
        Ok(())
    }
}

fn migrate(conn: &Connection) -> anyhow::Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let version = usize::try_from(version).unwrap_or(0);
    if version > MIGRATIONS.len() {
        anyhow::bail!(
            "chat database is from a newer Prep Stick (schema {version}, this build knows {})",
            MIGRATIONS.len()
        );
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
        tx.commit()?;
    }
    Ok(())
}

fn chat_row(r: &rusqlite::Row) -> rusqlite::Result<Chat> {
    Ok(Chat {
        id: r.get(0)?,
        title: r.get(1)?,
        created_at: r.get(2)?,
        updated_at: r.get(3)?,
    })
}

fn message_row(r: &rusqlite::Row) -> rusqlite::Result<Message> {
    let sources: String = r.get(3)?;
    let places: String = r.get(6)?;
    let verification: Option<String> = r.get(7)?;
    let attempts: Option<u32> = r.get(8)?;
    Ok(Message {
        id: r.get(0)?,
        role: r.get(1)?,
        content: r.get(2)?,
        sources: serde_json::from_str(&sources).unwrap_or_default(),
        places: serde_json::from_str(&places).unwrap_or_default(),
        status: r.get(4)?,
        created_at: r.get(5)?,
        verification: verification.map(|status| Verification {
            status,
            attempts: attempts.unwrap_or(1),
        }),
        high_risk: r.get::<_, i64>(9)? != 0,
    })
}

pub fn list_chats(c: &Connection) -> rusqlite::Result<Vec<Chat>> {
    let mut st = c.prepare(
        "SELECT id, title, created_at, updated_at FROM chats ORDER BY updated_at DESC, rowid DESC",
    )?;
    st.query_map([], chat_row)?.collect()
}

pub fn get_chat(c: &Connection, id: &str) -> rusqlite::Result<Option<Chat>> {
    c.query_row(
        "SELECT id, title, created_at, updated_at FROM chats WHERE id = ?1",
        [id],
        chat_row,
    )
    .optional()
}

pub fn create_chat(c: &Connection, title: &str) -> rusqlite::Result<Chat> {
    let t = now();
    let chat = Chat {
        id: new_id(),
        title: title.to_string(),
        created_at: t.clone(),
        updated_at: t,
    };
    c.execute(
        "INSERT INTO chats (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
        params![chat.id, chat.title, chat.created_at, chat.updated_at],
    )?;
    Ok(chat)
}

pub fn rename_chat(c: &Connection, id: &str, title: &str) -> rusqlite::Result<Option<Chat>> {
    c.execute(
        "UPDATE chats SET title = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, title, now()],
    )?;
    get_chat(c, id)
}

pub fn delete_chat(c: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM chats WHERE id = ?1", [id])? > 0)
}

pub fn list_messages(c: &Connection, chat_id: &str) -> rusqlite::Result<Vec<Message>> {
    let mut st = c.prepare(
        "SELECT id, role, content, sources, status, created_at, places, verification, attempts,
         high_risk FROM messages
         WHERE chat_id = ?1 ORDER BY seq",
    )?;
    st.query_map([chat_id], message_row)?.collect()
}

pub fn insert_message(
    c: &Connection,
    chat_id: &str,
    role: &str,
    content: &str,
    status: &str,
) -> rusqlite::Result<Message> {
    let m = Message {
        id: new_id(),
        role: role.to_string(),
        content: content.to_string(),
        sources: Vec::new(),
        places: Vec::new(),
        created_at: now(),
        status: status.to_string(),
        verification: None,
        high_risk: false,
    };
    c.execute(
        "INSERT INTO messages (id, chat_id, role, content, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![m.id, chat_id, m.role, m.content, m.status, m.created_at],
    )?;
    c.execute(
        "UPDATE chats SET updated_at = ?2 WHERE id = ?1",
        params![chat_id, m.created_at],
    )?;
    Ok(m)
}

/// Save an answer's text and status. With `done`, also its sources, map places, and
/// self-check result (written once, when the answer ends).
pub fn update_message(
    c: &Connection,
    id: &str,
    content: &str,
    status: &str,
    done: Option<Done>,
) -> rusqlite::Result<()> {
    match done {
        Some(d) => {
            let sources = serde_json::to_string(d.sources).unwrap_or_else(|_| "[]".into());
            let places = serde_json::to_string(d.places).unwrap_or_else(|_| "[]".into());
            c.execute(
                "UPDATE messages SET content = ?2, status = ?3, sources = ?4, places = ?5,
                 verification = ?6, attempts = ?7, high_risk = ?8
                 WHERE id = ?1",
                params![
                    id,
                    content,
                    status,
                    sources,
                    places,
                    d.verification.map(|v| v.status.as_str()),
                    d.verification.map(|v| v.attempts),
                    d.high_risk as i64
                ],
            )?;
        }
        None => {
            c.execute(
                "UPDATE messages SET content = ?2, status = ?3 WHERE id = ?1",
                params![id, content, status],
            )?;
        }
    }
    Ok(())
}

pub fn delete_message(c: &Connection, id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM messages WHERE id = ?1", [id])?;
    Ok(())
}

/// Rename a chat still called "New chat" from its first user message.
pub fn title_from_first_message(c: &Connection, chat_id: &str, text: &str) -> rusqlite::Result<()> {
    let Some(chat) = get_chat(c, chat_id)? else {
        return Ok(());
    };
    let users: i64 = c.query_row(
        "SELECT COUNT(*) FROM messages WHERE chat_id = ?1 AND role = 'user'",
        [chat_id],
        |r| r.get(0),
    )?;
    if chat.title != DEFAULT_TITLE || users != 1 {
        return Ok(());
    }
    let title = make_title(text);
    if !title.is_empty() {
        c.execute(
            "UPDATE chats SET title = ?2 WHERE id = ?1",
            params![chat_id, title],
        )?;
    }
    Ok(())
}

pub fn make_title(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= TITLE_CHARS {
        return flat;
    }
    let cut: String = flat.chars().take(TITLE_CHARS).collect();
    // Prefer ending on a word boundary.
    let cut = match cut.rfind(' ') {
        Some(i) if i > TITLE_CHARS / 2 => cut[..i].to_string(),
        _ => cut,
    };
    format!("{}...", cut.trim_end())
}

// ---------- notes ----------

pub const DEFAULT_NOTE_TITLE: &str = "Untitled note";

/// A note without its text (the list).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteInfo {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Notes, newest change first. With `query`, only titles that contain every word of
/// it (case-insensitive). Filtering happens here, not in SQL, so it works the same
/// when titles are sealed.
pub fn list_notes(c: &Connection, query: Option<&str>) -> rusqlite::Result<Vec<NoteInfo>> {
    let mut st = c.prepare(
        "SELECT id, title, created_at, updated_at FROM notes
         ORDER BY updated_at DESC, rowid DESC",
    )?;
    let all = st
        .query_map([], |r| {
            Ok(NoteInfo {
                id: r.get(0)?,
                title: r.get(1)?,
                created_at: r.get(2)?,
                updated_at: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let words: Vec<String> = query
        .unwrap_or("")
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        return Ok(all);
    }
    Ok(all
        .into_iter()
        .filter(|n| {
            let t = n.title.to_lowercase();
            words.iter().all(|w| t.contains(w.as_str()))
        })
        .collect())
}

pub fn get_note(c: &Connection, id: &str) -> rusqlite::Result<Option<Note>> {
    c.query_row(
        "SELECT id, title, body, created_at, updated_at FROM notes WHERE id = ?1",
        [id],
        |r| {
            Ok(Note {
                id: r.get(0)?,
                title: r.get(1)?,
                body: r.get(2)?,
                created_at: r.get(3)?,
                updated_at: r.get(4)?,
            })
        },
    )
    .optional()
}

pub fn create_note(c: &Connection, title: &str, body: &str) -> rusqlite::Result<Note> {
    let t = now();
    let note = Note {
        id: format!("note-{}", new_id()),
        title: title.to_string(),
        body: body.to_string(),
        created_at: t.clone(),
        updated_at: t,
    };
    c.execute(
        "INSERT INTO notes (id, title, body, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            note.id,
            note.title,
            note.body,
            note.created_at,
            note.updated_at
        ],
    )?;
    Ok(note)
}

/// Change the title, the text, or both. `Ok(None)` for an unknown id.
pub fn update_note(
    c: &Connection,
    id: &str,
    title: Option<&str>,
    body: Option<&str>,
) -> rusqlite::Result<Option<Note>> {
    let Some(mut note) = get_note(c, id)? else {
        return Ok(None);
    };
    if let Some(t) = title {
        note.title = t.to_string();
    }
    if let Some(b) = body {
        note.body = b.to_string();
    }
    note.updated_at = now();
    c.execute(
        "UPDATE notes SET title = ?2, body = ?3, updated_at = ?4 WHERE id = ?1",
        params![note.id, note.title, note.body, note.updated_at],
    )?;
    Ok(Some(note))
}

pub fn delete_note(c: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM notes WHERE id = ?1", [id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_and_crud() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("x/app.sqlite")).unwrap();
        let chat = db.with(|c| create_chat(c, DEFAULT_TITLE)).unwrap();
        db.with(|c| {
            insert_message(
                c,
                &chat.id,
                "user",
                "How do I store water for a long time?",
                "complete",
            )
        })
        .unwrap();
        db.with(|c| title_from_first_message(c, &chat.id, "How do I store water for a long time?"))
            .unwrap();
        let got = db.with(|c| get_chat(c, &chat.id)).unwrap().unwrap();
        assert_eq!(got.title, "How do I store water for a long time?");
        assert_eq!(db.with(|c| list_messages(c, &chat.id)).unwrap().len(), 1);
        assert!(db.with(|c| delete_chat(c, &chat.id)).unwrap());
        db.close().unwrap();
        // Reopen: migrations are idempotent.
        let db = Db::open(&dir.path().join("x/app.sqlite")).unwrap();
        assert!(db.with(list_chats).unwrap().is_empty());
        db.close().unwrap();
        assert!(
            !dir.path().join("x/app.sqlite-wal").exists()
                || std::fs::metadata(dir.path().join("x/app.sqlite-wal"))
                    .unwrap()
                    .len()
                    == 0
        );
    }

    #[test]
    fn places_are_saved_and_old_databases_migrate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.sqlite");
        // A version 1 database with one answer, as earlier builds wrote it.
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(MIGRATIONS[0]).unwrap();
            c.execute_batch(
                "PRAGMA user_version = 1;
                 INSERT INTO chats VALUES ('c', 't', 'x', 'x');
                 INSERT INTO messages (id, chat_id, role, content, status, created_at)
                 VALUES ('m', 'c', 'assistant', 'old answer', 'complete', 'x');",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let old = db.with(|c| list_messages(c, "c")).unwrap();
        assert!(old[0].places.is_empty());
        let place = ShowPlace {
            name: "Mercy Hospital".into(),
            kind: "hospital".into(),
            lat: 38.6,
            lon: -90.2,
            zoom: 14.0,
        };
        db.with(|c| {
            update_message(
                c,
                "m",
                "It is 2 km north.",
                "complete",
                Some(Done {
                    sources: &[],
                    places: std::slice::from_ref(&place),
                    verification: Some(&Verification {
                        status: "unverified".into(),
                        attempts: 3,
                    }),
                    high_risk: true,
                }),
            )
        })
        .unwrap();
        // Saving progress without `done` keeps the places.
        db.with(|c| update_message(c, "m", "It is 2 km north.", "complete", None))
            .unwrap();
        let got = db.with(|c| list_messages(c, "c")).unwrap();
        assert_eq!(got[0].places, vec![place]);
        let json = serde_json::to_value(&got[0]).unwrap();
        assert_eq!(json["places"][0]["name"], "Mercy Hospital");
        assert_eq!(json["verification"]["status"], "unverified");
        assert_eq!(json["verification"]["attempts"], 3);
        assert_eq!(json["high_risk"], true);
        // A version 1 answer has no self-check result.
        assert!(old[0].verification.is_none() && !old[0].high_risk);
    }

    #[test]
    fn notes_crud_and_title_search() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("app.sqlite")).unwrap();
        let a = db
            .with(|c| create_note(c, "Water plan", "Two gallons a day"))
            .unwrap();
        db.with(|c| create_note(c, "Radio frequencies", ""))
            .unwrap();
        let all = db.with(|c| list_notes(c, None)).unwrap();
        assert_eq!(all.len(), 2);
        let hits = db.with(|c| list_notes(c, Some("WATER"))).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, a.id);
        assert!(
            db.with(|c| list_notes(c, Some("plan radio")))
                .unwrap()
                .is_empty()
        );
        let got = db
            .with(|c| update_note(c, &a.id, None, Some("Three gallons a day")))
            .unwrap()
            .unwrap();
        assert_eq!(got.title, "Water plan");
        assert_eq!(got.body, "Three gallons a day");
        assert!(
            db.with(|c| update_note(c, "nope", Some("x"), None))
                .unwrap()
                .is_none()
        );
        assert!(db.with(|c| delete_note(c, &a.id)).unwrap());
        assert!(db.with(|c| get_note(c, &a.id)).unwrap().is_none());
    }

    #[test]
    fn long_titles_are_cut() {
        let t = make_title(&"word ".repeat(40));
        assert!(t.ends_with("..."));
        assert!(t.chars().count() <= TITLE_CHARS + 3);
    }
}
