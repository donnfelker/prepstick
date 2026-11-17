//! Chats and messages in SQLite (WAL, `synchronous=NORMAL`). Schema version lives in
//! `PRAGMA user_version`. All calls block; async code goes through [`Db::call`].
//!
//! With the passphrase lock set, chat titles, message text, sources, places, and notes
//! are sealed field by field (see `vault` and
//! docs/decisions/2026-11-14-encrypted-chats-and-notes.md). Every function here goes
//! through [`Conn`], which seals on write and opens on read, so callers never see the
//! difference.

use std::ops::Deref;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, anyhow};
use prepstick_library::citations::Source;
use prepstick_maps::ShowPlace;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::images::ImageRef;
use crate::vault::{DataKey, LockMeta};

pub const DEFAULT_TITLE: &str = "New chat";
const TITLE_CHARS: usize = 60;

pub struct Db {
    inner: Mutex<Option<Inner>>,
}

struct Inner {
    conn: Connection,
    /// The lock row, when a passphrase is set.
    meta: Option<LockMeta>,
    /// The data key, only while unlocked. Dropping it zeroizes it.
    key: Option<DataKey>,
}

/// Prep Stick is locked: the data key is not in memory.
#[derive(Debug, thiserror::Error)]
#[error("Prep Stick is locked.")]
pub struct Locked;

/// A sealed value did not open with the data key (damaged or moved).
#[derive(Debug, thiserror::Error)]
#[error("a sealed value in the chat database did not open: {0}")]
pub struct Unreadable(String);

fn locked() -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(Locked))
}

/// True when `err` (anywhere in its chain) is [`Locked`].
pub fn is_locked_error(err: &anyhow::Error) -> bool {
    err.chain().any(|e| {
        e.is::<Locked>()
            || matches!(
                e.downcast_ref::<rusqlite::Error>(),
                Some(rusqlite::Error::ToSqlConversionFailure(inner)) if inner.is::<Locked>()
            )
    })
}

enum Sealing<'a> {
    /// No passphrase: plain text.
    Off,
    /// Passphrase set, key not in memory: every read and write of sealed fields fails.
    Locked,
    On(&'a DataKey),
}

/// The connection plus the sealing state. Derefs to [`Connection`].
pub struct Conn<'a> {
    conn: &'a Connection,
    sealing: Sealing<'a>,
}

impl Deref for Conn<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.conn
    }
}

impl Conn<'_> {
    /// Value to store for `text` in field `aad` (for example `chat:title:<id>`).
    pub fn seal(&self, aad: &str, text: &str) -> rusqlite::Result<String> {
        match self.sealing {
            Sealing::Off => Ok(text.to_string()),
            Sealing::Locked => Err(locked()),
            Sealing::On(key) => Ok(key.seal(aad, text.as_bytes())),
        }
    }

    /// Text of a stored value in field `aad`.
    pub fn open(&self, aad: &str, stored: String) -> rusqlite::Result<String> {
        match self.sealing {
            Sealing::Off => Ok(stored),
            Sealing::Locked => Err(locked()),
            Sealing::On(key) => key.open_str(aad, &stored).map_err(|e| {
                rusqlite::Error::ToSqlConversionFailure(Box::new(Unreadable(format!("{aad}: {e}"))))
            }),
        }
    }
}

/// Field name and row id, used as associated data so a sealed value only opens in its
/// own place.
fn aad(field: &str, id: &str) -> String {
    format!("{field}:{id}")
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
    /// Photos attached to a user message (`crate::images`). Empty otherwise.
    pub images: Vec<ImageRef>,
    /// An answer about a photo of a living thing, water, or an injury: the UI shows the
    /// fixed photo notice.
    pub photo_notice: bool,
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
    pub photo_notice: bool,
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
    // 5: the passphrase lock (one row; JSON `vault::LockMeta`).
    "CREATE TABLE lock (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        meta TEXT NOT NULL
    );",
    // 6: photos on user messages (ids and sizes; the files are in data/images/<chat>/).
    "ALTER TABLE messages ADD COLUMN images TEXT NOT NULL DEFAULT '[]';",
    // 7: the fixed photo notice on an answer.
    "ALTER TABLE messages ADD COLUMN photo_notice INTEGER NOT NULL DEFAULT 0;",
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
        // Deleted and overwritten rows are zeroed in the file, not just marked free.
        conn.execute_batch(
            "PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;",
        )?;
        migrate(&conn)?;
        let meta = read_meta(&conn)?;
        Ok(Self {
            inner: Mutex::new(Some(Inner {
                conn,
                meta,
                key: None,
            })),
        })
    }

    fn inner<T>(&self, f: impl FnOnce(&mut Inner) -> anyhow::Result<T>) -> anyhow::Result<T> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| anyhow!("database lock poisoned"))?;
        let inner = guard
            .as_mut()
            .ok_or_else(|| anyhow!("database is closed"))?;
        f(inner)
    }

    /// Run `f` on the connection (blocking).
    pub fn with<T>(&self, f: impl FnOnce(&Conn) -> rusqlite::Result<T>) -> anyhow::Result<T> {
        self.inner(|inner| {
            let sealing = match (&inner.meta, &inner.key) {
                (None, _) => Sealing::Off,
                (Some(_), None) => Sealing::Locked,
                (Some(_), Some(k)) => Sealing::On(k),
            };
            Ok(f(&Conn {
                conn: &inner.conn,
                sealing,
            })?)
        })
    }

    // ---------- passphrase lock ----------

    /// The lock row, when a passphrase is set.
    pub fn lock_meta(&self) -> Option<LockMeta> {
        self.inner(|i| Ok(i.meta.clone())).ok().flatten()
    }

    /// `(passphrase set, locked)`.
    pub fn lock_state(&self) -> (bool, bool) {
        self.inner(|i| Ok((i.meta.is_some(), i.meta.is_some() && i.key.is_none())))
            .unwrap_or((false, false))
    }

    /// A passphrase is set and the key is not in memory.
    pub fn is_locked(&self) -> bool {
        self.lock_state().1
    }

    /// Keep `key` in memory (after the passphrase checked out).
    pub fn set_key(&self, key: DataKey) -> anyhow::Result<()> {
        self.inner(|i| {
            if i.meta.is_none() {
                anyhow::bail!("no passphrase is set");
            }
            i.key = Some(key);
            Ok(())
        })
    }

    /// Drop the key from memory (zeroized on drop). True when it was unlocked.
    pub fn lock(&self) -> bool {
        self.inner(|i| Ok(i.key.take().is_some())).unwrap_or(false)
    }

    /// Run `f` with the data key: `None` with no passphrase, [`Locked`] while locked.
    pub fn with_key<T>(&self, f: impl FnOnce(Option<&DataKey>) -> T) -> anyhow::Result<T> {
        self.inner(|i| match (&i.meta, &i.key) {
            (None, _) => Ok(f(None)),
            (Some(_), None) => Err(Locked.into()),
            (Some(_), Some(k)) => Ok(f(Some(k))),
        })
    }

    /// Save a new lock row (a changed passphrase or auto-lock time).
    pub fn update_meta(&self, meta: &LockMeta) -> anyhow::Result<()> {
        self.inner(|i| {
            if i.meta.is_none() {
                anyhow::bail!("no passphrase is set");
            }
            write_meta(&i.conn, meta)?;
            i.meta = Some(meta.clone());
            Ok(())
        })
    }

    /// Set the passphrase: seal every existing chat title, message, and note with `key`
    /// and save `meta`, in one transaction. Then rebuild the file and empty the WAL so
    /// the old plain text is not left in free pages. Stays unlocked.
    pub fn enable_lock(&self, meta: LockMeta, key: DataKey) -> anyhow::Result<()> {
        self.inner(|i| {
            if i.meta.is_some() {
                anyhow::bail!("a passphrase is already set");
            }
            let tx = i.conn.unchecked_transaction()?;
            {
                let c = Conn {
                    conn: &tx,
                    sealing: Sealing::On(&key),
                };
                reseal_all(&c, |_, v| Ok(v), |a, v| c.seal(a, &v))?;
            }
            write_meta(&tx, &meta)?;
            tx.commit()?;
            i.meta = Some(meta);
            i.key = Some(key);
            scrub(&i.conn)
        })
    }

    /// Remove the passphrase: open every sealed field, store it as plain text, and
    /// delete the lock row, in one transaction. Needs the key in memory.
    pub fn disable_lock(&self) -> anyhow::Result<()> {
        self.inner(|i| {
            let Some(key) = i.key.as_ref() else {
                return Err(Locked.into());
            };
            let tx = i.conn.unchecked_transaction()?;
            {
                let c = Conn {
                    conn: &tx,
                    sealing: Sealing::On(key),
                };
                reseal_all(&c, |a, v| c.open(a, v), |_, v| Ok(v))?;
            }
            tx.execute("DELETE FROM lock", [])?;
            tx.commit()?;
            i.meta = None;
            i.key = None;
            Ok(())
        })
    }

    /// Run `f` on a blocking thread.
    pub async fn call<T, F>(self: &Arc<Self>, f: F) -> anyhow::Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Conn) -> rusqlite::Result<T> + Send + 'static,
    {
        let db = Arc::clone(self);
        tokio::task::spawn_blocking(move || db.with(f)).await?
    }

    /// Checkpoint the WAL into the main file and close. Later calls fail.
    pub fn close(&self) -> anyhow::Result<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| anyhow!("database lock poisoned"))?;
        if let Some(inner) = guard.take() {
            drop(inner.key);
            inner
                .conn
                .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            inner.conn.close().map_err(|(_, e)| e)?;
        }
        Ok(())
    }
}

fn read_meta(conn: &Connection) -> anyhow::Result<Option<LockMeta>> {
    let raw: Option<String> = conn
        .query_row("SELECT meta FROM lock WHERE id = 1", [], |r| r.get(0))
        .optional()?;
    raw.map(|r| {
        serde_json::from_str(&r).context("the lock settings in the chat database are damaged")
    })
    .transpose()
}

fn write_meta(conn: &Connection, meta: &LockMeta) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO lock (id, meta) VALUES (1, ?1)
         ON CONFLICT(id) DO UPDATE SET meta = excluded.meta",
        [serde_json::to_string(meta)?],
    )?;
    Ok(())
}

/// Rebuild the database file and empty the WAL, so text from before the lock is not
/// left in free pages or old WAL frames.
fn scrub(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
    Ok(())
}

/// Rewrite every sealable field: `read` turns the stored value into text, `write`
/// turns text into the value to store.
fn reseal_all(
    c: &Conn,
    read: impl Fn(&str, String) -> rusqlite::Result<String>,
    write: impl Fn(&str, String) -> rusqlite::Result<String>,
) -> rusqlite::Result<()> {
    let both = |field: &str, id: &str, v: String| -> rusqlite::Result<String> {
        let a = aad(field, id);
        write(&a, read(&a, v)?)
    };
    let chats: Vec<(String, String)> = c
        .prepare("SELECT id, title FROM chats")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, title) in chats {
        c.execute(
            "UPDATE chats SET title = ?2 WHERE id = ?1",
            params![id, both("chat:title", &id, title)?],
        )?;
    }
    let msgs: Vec<(String, String, String, String)> = c
        .prepare("SELECT id, content, sources, places FROM messages")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, content, sources, places) in msgs {
        c.execute(
            "UPDATE messages SET content = ?2, sources = ?3, places = ?4 WHERE id = ?1",
            params![
                id,
                both("msg:content", &id, content)?,
                both("msg:sources", &id, sources)?,
                both("msg:places", &id, places)?
            ],
        )?;
    }
    let notes: Vec<(String, String, String)> = c
        .prepare("SELECT id, title, body FROM notes")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, title, body) in notes {
        c.execute(
            "UPDATE notes SET title = ?2, body = ?3 WHERE id = ?1",
            params![
                id,
                both("note:title", &id, title)?,
                both("note:body", &id, body)?
            ],
        )?;
    }
    Ok(())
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

fn chat_row(c: &Conn, r: &rusqlite::Row) -> rusqlite::Result<Chat> {
    let id: String = r.get(0)?;
    Ok(Chat {
        title: c.open(&aad("chat:title", &id), r.get(1)?)?,
        id,
        created_at: r.get(2)?,
        updated_at: r.get(3)?,
    })
}

fn message_row(c: &Conn, r: &rusqlite::Row) -> rusqlite::Result<Message> {
    let id: String = r.get(0)?;
    let sources = c.open(&aad("msg:sources", &id), r.get(3)?)?;
    let places = c.open(&aad("msg:places", &id), r.get(6)?)?;
    let verification: Option<String> = r.get(7)?;
    let attempts: Option<u32> = r.get(8)?;
    Ok(Message {
        content: c.open(&aad("msg:content", &id), r.get(2)?)?,
        id,
        role: r.get(1)?,
        sources: serde_json::from_str(&sources).unwrap_or_default(),
        places: serde_json::from_str(&places).unwrap_or_default(),
        status: r.get(4)?,
        created_at: r.get(5)?,
        verification: verification.map(|status| Verification {
            status,
            attempts: attempts.unwrap_or(1),
        }),
        high_risk: r.get::<_, i64>(9)? != 0,
        images: serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or_default(),
        photo_notice: r.get::<_, i64>(11)? != 0,
    })
}

pub fn list_chats(c: &Conn) -> rusqlite::Result<Vec<Chat>> {
    let mut st = c.prepare(
        "SELECT id, title, created_at, updated_at FROM chats ORDER BY updated_at DESC, rowid DESC",
    )?;
    st.query_map([], |r| chat_row(c, r))?.collect()
}

pub fn get_chat(c: &Conn, id: &str) -> rusqlite::Result<Option<Chat>> {
    c.query_row(
        "SELECT id, title, created_at, updated_at FROM chats WHERE id = ?1",
        [id],
        |r| chat_row(c, r),
    )
    .optional()
}

pub fn create_chat(c: &Conn, title: &str) -> rusqlite::Result<Chat> {
    let t = now();
    let chat = Chat {
        id: new_id(),
        title: title.to_string(),
        created_at: t.clone(),
        updated_at: t,
    };
    c.execute(
        "INSERT INTO chats (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
        params![
            chat.id,
            c.seal(&aad("chat:title", &chat.id), &chat.title)?,
            chat.created_at,
            chat.updated_at
        ],
    )?;
    Ok(chat)
}

/// Renaming leaves `updated_at` alone: the chat list is ordered by activity, not by name changes.
pub fn rename_chat(c: &Conn, id: &str, title: &str) -> rusqlite::Result<Option<Chat>> {
    c.execute(
        "UPDATE chats SET title = ?2 WHERE id = ?1",
        params![id, c.seal(&aad("chat:title", id), title)?],
    )?;
    get_chat(c, id)
}

pub fn delete_chat(c: &Conn, id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM chats WHERE id = ?1", [id])? > 0)
}

pub fn list_messages(c: &Conn, chat_id: &str) -> rusqlite::Result<Vec<Message>> {
    let mut st = c.prepare(
        "SELECT id, role, content, sources, status, created_at, places, verification, attempts,
         high_risk, images, photo_notice FROM messages
         WHERE chat_id = ?1 ORDER BY seq",
    )?;
    st.query_map([chat_id], |r| message_row(c, r))?.collect()
}

pub fn insert_message(
    c: &Conn,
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
        images: Vec::new(),
        photo_notice: false,
    };
    c.execute(
        "INSERT INTO messages (id, chat_id, role, content, sources, places, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            m.id,
            chat_id,
            m.role,
            c.seal(&aad("msg:content", &m.id), &m.content)?,
            c.seal(&aad("msg:sources", &m.id), "[]")?,
            c.seal(&aad("msg:places", &m.id), "[]")?,
            m.status,
            m.created_at
        ],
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
    c: &Conn,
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
                 verification = ?6, attempts = ?7, high_risk = ?8, photo_notice = ?9
                 WHERE id = ?1",
                params![
                    id,
                    c.seal(&aad("msg:content", id), content)?,
                    status,
                    c.seal(&aad("msg:sources", id), &sources)?,
                    c.seal(&aad("msg:places", id), &places)?,
                    d.verification.map(|v| v.status.as_str()),
                    d.verification.map(|v| v.attempts),
                    d.high_risk as i64,
                    d.photo_notice as i64
                ],
            )?;
        }
        None => {
            c.execute(
                "UPDATE messages SET content = ?2, status = ?3 WHERE id = ?1",
                params![id, c.seal(&aad("msg:content", id), content)?, status],
            )?;
        }
    }
    Ok(())
}

/// Attach photos to a message (a user message, right after it is inserted).
pub fn set_message_images(c: &Conn, id: &str, images: &[ImageRef]) -> rusqlite::Result<()> {
    let json = serde_json::to_string(images).unwrap_or_else(|_| "[]".into());
    c.execute(
        "UPDATE messages SET images = ?2 WHERE id = ?1",
        params![id, json],
    )?;
    Ok(())
}

pub fn delete_message(c: &Conn, id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM messages WHERE id = ?1", [id])?;
    Ok(())
}

/// Rename a chat still called "New chat" from its first user message.
pub fn title_from_first_message(c: &Conn, chat_id: &str, text: &str) -> rusqlite::Result<()> {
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
            params![chat_id, c.seal(&aad("chat:title", chat_id), &title)?],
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
pub fn list_notes(c: &Conn, query: Option<&str>) -> rusqlite::Result<Vec<NoteInfo>> {
    let mut st = c.prepare(
        "SELECT id, title, created_at, updated_at FROM notes
         ORDER BY updated_at DESC, rowid DESC",
    )?;
    let all = st
        .query_map([], |r| {
            let id: String = r.get(0)?;
            Ok(NoteInfo {
                title: c.open(&aad("note:title", &id), r.get(1)?)?,
                id,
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

pub fn get_note(c: &Conn, id: &str) -> rusqlite::Result<Option<Note>> {
    c.query_row(
        "SELECT id, title, body, created_at, updated_at FROM notes WHERE id = ?1",
        [id],
        |r| {
            let id: String = r.get(0)?;
            Ok(Note {
                title: c.open(&aad("note:title", &id), r.get(1)?)?,
                body: c.open(&aad("note:body", &id), r.get(2)?)?,
                id,
                created_at: r.get(3)?,
                updated_at: r.get(4)?,
            })
        },
    )
    .optional()
}

pub fn create_note(c: &Conn, title: &str, body: &str) -> rusqlite::Result<Note> {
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
            c.seal(&aad("note:title", &note.id), &note.title)?,
            c.seal(&aad("note:body", &note.id), &note.body)?,
            note.created_at,
            note.updated_at
        ],
    )?;
    Ok(note)
}

/// Change the title, the text, or both. `Ok(None)` for an unknown id.
pub fn update_note(
    c: &Conn,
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
        params![
            note.id,
            c.seal(&aad("note:title", &note.id), &note.title)?,
            c.seal(&aad("note:body", &note.id), &note.body)?,
            note.updated_at
        ],
    )?;
    Ok(Some(note))
}

pub fn delete_note(c: &Conn, id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM notes WHERE id = ?1", [id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `fixtures/databases/`: one chat database per schema version a release shipped.
    fn fixture_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/databases")
    }

    /// Writes `fixtures/databases/app-schema-<n>.sqlite` for every schema in MIGRATIONS
    /// that has no fixture yet, as that schema's release would have left it. Run after
    /// adding a migration: `cargo test -p prepstick-server -- --ignored write_fixture`.
    #[test]
    #[ignore = "writes fixture files into the repository"]
    fn write_fixture_databases() {
        let dir = fixture_dir();
        std::fs::create_dir_all(&dir).unwrap();
        for n in 1..=MIGRATIONS.len() {
            let path = dir.join(format!("app-schema-{n}.sqlite"));
            if path.exists() {
                continue;
            }
            let c = Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..n] {
                c.execute_batch(sql).unwrap();
            }
            c.execute_batch(&format!(
                "PRAGMA user_version = {n};
                 INSERT INTO chats VALUES ('fixture-chat', 'Fixture chat', '2026-11-01T00:00:00.000Z', '2026-11-01T00:00:00.000Z');
                 INSERT INTO messages (id, chat_id, role, content, status, created_at)
                 VALUES ('fixture-q', 'fixture-chat', 'user', 'How do I store water?', 'complete', '2026-11-01T00:00:00.000Z'),
                        ('fixture-a', 'fixture-chat', 'assistant', 'Answer from schema {n}.', 'complete', '2026-11-01T00:00:01.000Z');"
            ))
            .unwrap();
            if n >= 4 {
                c.execute_batch(
                    "INSERT INTO notes VALUES ('fixture-note', 'Fixture note', 'Kept across updates.', '2026-11-01T00:00:00.000Z', '2026-11-01T00:00:00.000Z');",
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn fixture_databases_from_every_schema_migrate() {
        let mut seen = std::collections::BTreeSet::new();
        for e in std::fs::read_dir(fixture_dir()).unwrap() {
            let src = e.unwrap().path();
            if src.extension().is_none_or(|x| x != "sqlite") {
                continue;
            }
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("app.sqlite");
            std::fs::copy(&src, &path).unwrap();
            let schema: i64 = Connection::open(&path)
                .unwrap()
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            let db = Db::open(&path).unwrap();
            let chats = db.with(list_chats).unwrap();
            assert_eq!(chats.len(), 1, "{}", src.display());
            assert_eq!(chats[0].title, "Fixture chat");
            let msgs = db.with(|c| list_messages(c, "fixture-chat")).unwrap();
            assert_eq!(msgs.len(), 2);
            assert_eq!(msgs[1].content, format!("Answer from schema {schema}."));
            if schema >= 4 {
                let note = db.with(|c| get_note(c, "fixture-note")).unwrap().unwrap();
                assert_eq!(note.body, "Kept across updates.");
            }
            // Migrated to the newest schema.
            let now: i64 = db
                .with(|c| c.query_row("PRAGMA user_version", [], |r| r.get(0)))
                .unwrap();
            assert_eq!(now as usize, MIGRATIONS.len());
            db.close().unwrap();
            seen.insert(schema as usize);
        }
        let want: std::collections::BTreeSet<usize> = (1..=MIGRATIONS.len()).collect();
        assert_eq!(
            seen, want,
            "a fixture for every schema; run write_fixture_databases after adding a migration"
        );
    }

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
    fn rename_keeps_list_order() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("app.sqlite")).unwrap();
        let older = db.with(|c| create_chat(c, "Older")).unwrap();
        db.with(|c| {
            c.execute(
                "UPDATE chats SET updated_at = '2000-01-01T00:00:00Z' WHERE id = ?1",
                [&older.id],
            )
        })
        .unwrap();
        let newer = db.with(|c| create_chat(c, "Newer")).unwrap();
        let renamed = db
            .with(|c| rename_chat(c, &older.id, "Renamed"))
            .unwrap()
            .unwrap();
        assert_eq!(renamed.title, "Renamed");
        assert_eq!(renamed.updated_at, "2000-01-01T00:00:00Z");
        let ids: Vec<String> = db
            .with(list_chats)
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, vec![newer.id, older.id]);
        db.close().unwrap();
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
            route: None,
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
                    photo_notice: true,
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
        assert_eq!(json["photo_notice"], true);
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
