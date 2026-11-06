//! SQLite schema shared by the bundled library index and the documents index.
//!
//! Both databases use the same tables, so one search query runs against either:
//!
//! ```sql
//! meta(key TEXT PRIMARY KEY, value TEXT)            -- schema_version, built_at
//! packs(id, name, date, article_count)              -- bundled index only
//! articles(id, pack, title, source_url, license, credit, origin, weight)
//! passages(pid INTEGER PRIMARY KEY, article_id, idx, text)   UNIQUE(article_id, idx)
//! passages_src  VIEW (pid, title, text)             -- passages joined to their title
//! passages_fts  FTS5(title, text)                   -- external content = passages_src
//! documents(id, file_name, size_bytes, mtime_ns, passage_count, added_at)  -- documents index only
//! ```
//!
//! - `origin` is `"library"` or `"documents"`.
//! - `weight` multiplies the BM25 relevance: official sources (government,
//!   MedlinePlus) are 1.5, encyclopedia content 1.0, user documents 1.25.
//! - `passages_fts` is an external-content FTS5 table over a view, so passage text is
//!   stored once while `snippet()` still works. The tokenizer is
//!   `porter unicode61 remove_diacritics 2`. Rows are ranked with
//!   `bm25(passages_fts, 2.0, 1.0)`, which counts a title match twice.
//! - Deleting a passage needs the FTS5 `'delete'` command with the old title and text
//!   (see `Library::remove_document`).

use anyhow::{Context, Result, bail};
use rusqlite::Connection;

pub const SCHEMA_VERSION: &str = "1";

/// Relevance weight for official sources (US government, MedlinePlus).
pub const WEIGHT_OFFICIAL: f64 = 1.5;
/// Relevance weight for encyclopedia and other content.
pub const WEIGHT_DEFAULT: f64 = 1.0;
/// Relevance weight for the user's own documents.
pub const WEIGHT_DOCUMENTS: f64 = 1.25;

pub const ORIGIN_LIBRARY: &str = "library";
pub const ORIGIN_DOCUMENTS: &str = "documents";

const CORE: &str = r#"
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS packs (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    date          TEXT NOT NULL,
    article_count INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS articles (
    id         TEXT PRIMARY KEY,
    pack       TEXT,
    title      TEXT NOT NULL,
    source_url TEXT,
    license    TEXT,
    credit     TEXT,
    origin     TEXT NOT NULL,
    weight     REAL NOT NULL DEFAULT 1.0
);
CREATE TABLE IF NOT EXISTS passages (
    pid        INTEGER PRIMARY KEY,
    article_id TEXT NOT NULL,
    idx        INTEGER NOT NULL,
    text       TEXT NOT NULL,
    UNIQUE (article_id, idx)
);
CREATE VIEW IF NOT EXISTS passages_src AS
    SELECT p.pid AS pid, a.title AS title, p.text AS text
    FROM passages p JOIN articles a ON a.id = p.article_id;
CREATE VIRTUAL TABLE IF NOT EXISTS passages_fts USING fts5(
    title, text,
    content = 'passages_src',
    content_rowid = 'pid',
    tokenize = 'porter unicode61 remove_diacritics 2'
);
"#;

const DOCUMENTS: &str = r#"
CREATE TABLE IF NOT EXISTS documents (
    id            TEXT PRIMARY KEY,
    file_name     TEXT NOT NULL UNIQUE,
    size_bytes    INTEGER NOT NULL,
    mtime_ns      INTEGER NOT NULL,
    passage_count INTEGER NOT NULL,
    added_at      TEXT NOT NULL
);
"#;

/// Create the library tables (used by `library-build` and tests).
pub fn create_library(conn: &Connection) -> Result<()> {
    conn.execute_batch(CORE)
        .context("creating library schema")?;
    set_version(conn)
}

/// Create the documents tables if they are missing.
pub fn create_documents(conn: &Connection) -> Result<()> {
    conn.execute_batch(CORE)
        .context("creating documents schema")?;
    conn.execute_batch(DOCUMENTS)
        .context("creating documents schema")?;
    set_version(conn)
}

fn set_version(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('schema_version', ?1)",
        [SCHEMA_VERSION],
    )?;
    Ok(())
}

/// Fail with a clear message when an index was built with another schema.
pub fn check_version(conn: &Connection, what: &str) -> Result<()> {
    let v: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .ok();
    match v.as_deref() {
        Some(SCHEMA_VERSION) => Ok(()),
        Some(other) => {
            bail!("{what} uses schema version {other}, this build reads version {SCHEMA_VERSION}")
        }
        None => bail!("{what} is not a Prep Stick index (no schema version)"),
    }
}

/// Insert one article and its passages, indexing them in FTS5.
pub(crate) fn insert_article(
    conn: &Connection,
    row: &ArticleRow<'_>,
    passages: &[String],
) -> Result<()> {
    conn.execute(
        "INSERT INTO articles (id, pack, title, source_url, license, credit, origin, weight)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            row.id,
            row.pack,
            row.title,
            row.source_url,
            row.license,
            row.credit,
            row.origin,
            row.weight
        ],
    )
    .with_context(|| format!("inserting article {}", row.id))?;
    let mut ins_p =
        conn.prepare_cached("INSERT INTO passages (article_id, idx, text) VALUES (?1, ?2, ?3)")?;
    let mut ins_f =
        conn.prepare_cached("INSERT INTO passages_fts (rowid, title, text) VALUES (?1, ?2, ?3)")?;
    for (i, text) in passages.iter().enumerate() {
        ins_p.execute(rusqlite::params![row.id, i as i64, text])?;
        let pid = conn.last_insert_rowid();
        ins_f.execute(rusqlite::params![pid, row.title, text])?;
    }
    Ok(())
}

/// Remove one article, its passages, and their FTS5 rows. Missing ids are a no-op.
pub(crate) fn delete_article(conn: &Connection, id: &str) -> Result<()> {
    let title: Option<String> = conn
        .query_row("SELECT title FROM articles WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .ok();
    let Some(title) = title else { return Ok(()) };
    {
        let mut sel = conn.prepare("SELECT pid, text FROM passages WHERE article_id = ?1")?;
        let rows: Vec<(i64, String)> = sel
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut del = conn.prepare_cached(
            "INSERT INTO passages_fts (passages_fts, rowid, title, text) VALUES ('delete', ?1, ?2, ?3)",
        )?;
        for (pid, text) in rows {
            del.execute(rusqlite::params![pid, title, text])?;
        }
    }
    conn.execute("DELETE FROM passages WHERE article_id = ?1", [id])?;
    conn.execute("DELETE FROM articles WHERE id = ?1", [id])?;
    Ok(())
}

pub(crate) struct ArticleRow<'a> {
    pub id: &'a str,
    pub pack: Option<&'a str>,
    pub title: &'a str,
    pub source_url: Option<&'a str>,
    pub license: Option<&'a str>,
    pub credit: Option<&'a str>,
    pub origin: &'a str,
    pub weight: f64,
}
