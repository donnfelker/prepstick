//! SQLite schema shared by the bundled library index and the documents index.
//!
//! Both databases use the same tables, so one search query runs against either:
//!
//! ```sql
//! meta(key TEXT PRIMARY KEY, value TEXT)            -- schema_version, built_at
//! packs(id, name, date, article_count)              -- bundled index only
//! articles(id, pack, title, source_url, license, credit, origin, weight, category, letter)
//! browse_counts(pack, category, letter, n)          -- bundled index only, filled by the builder
//! passages(pid INTEGER PRIMARY KEY, article_id, idx, text)   UNIQUE(article_id, idx)
//! passages_src  VIEW (pid, title, text)             -- passages joined to their title
//! passages_fts  FTS5(title, text)                   -- external content = passages_src
//! documents(id, file_name, size_bytes, mtime_ns, passage_count, added_at)  -- documents index only
//! ```
//!
//! - `origin` is `"library"` or `"documents"`.
//! - `category` is the browse group ("Other" when the source gave none) and `letter`
//!   is the title's first letter, `A` to `Z`, or `#` for anything else (see
//!   [`title_letter`]). Indexes on `(pack, category, letter, title COLLATE NOCASE)`,
//!   `(pack, letter, title COLLATE NOCASE)`, and `(pack, title COLLATE NOCASE)` keep
//!   browse queries off full scans; `browse_counts` holds precomputed counts.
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

/// Version 2 added `articles.category`, `articles.letter`, browse indexes, and
/// `browse_counts`. Version 1 indexes are still read (browse treats every article as
/// "Other"); a version 1 documents index is migrated in place.
pub const SCHEMA_VERSION: &str = "2";
/// Oldest schema this build can read.
pub const OLDEST_READABLE_VERSION: &str = "1";
/// Category reported for articles with none.
pub const CATEGORY_OTHER: &str = "Other";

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
    weight     REAL NOT NULL DEFAULT 1.0,
    category   TEXT NOT NULL DEFAULT 'Other',
    letter     TEXT NOT NULL DEFAULT '#'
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

/// Browse indexes. Run after `CORE`, and after the v1 to v2 column migration.
const BROWSE: &str = r#"
CREATE INDEX IF NOT EXISTS articles_browse_cat
    ON articles (pack, category, letter, title COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS articles_browse_letter
    ON articles (pack, letter, title COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS articles_browse_title
    ON articles (pack, title COLLATE NOCASE);
CREATE TABLE IF NOT EXISTS browse_counts (
    pack     TEXT NOT NULL,
    category TEXT NOT NULL,
    letter   TEXT NOT NULL,
    n        INTEGER NOT NULL,
    PRIMARY KEY (pack, category, letter)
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
    conn.execute_batch(BROWSE)
        .context("creating library browse indexes")?;
    set_text_normalization(conn)?;
    set_version(conn)
}

/// The `text_normalization` recorded in `meta`, if any.
pub fn text_normalization(conn: &Connection) -> Option<String> {
    conn.query_row(
        "SELECT value FROM meta WHERE key = 'text_normalization'",
        [],
        |r| r.get(0),
    )
    .ok()
}

pub fn set_text_normalization(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('text_normalization', ?1)",
        [TEXT_NORMALIZATION],
    )?;
    Ok(())
}

/// Fill `browse_counts` from `articles`. The builder calls this once, on a fresh
/// index, after every article is inserted.
pub fn fill_browse_counts(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "INSERT OR REPLACE INTO browse_counts (pack, category, letter, n)
             SELECT COALESCE(pack, ''), category, letter, COUNT(*) FROM articles
             GROUP BY 1, 2, 3;",
    )
    .context("filling browse_counts")?;
    Ok(())
}

/// Create the documents tables if they are missing, and migrate a version 1
/// documents index to the current schema.
pub fn create_documents(conn: &Connection) -> Result<()> {
    conn.execute_batch(CORE)
        .context("creating documents schema")?;
    migrate_v1_articles(conn)?;
    conn.execute_batch(BROWSE)
        .context("creating documents browse indexes")?;
    conn.execute_batch(DOCUMENTS)
        .context("creating documents schema")?;
    set_version(conn)
}

fn article_columns(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info('articles')")?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(cols)
}

/// Does this database's `articles` table have the version 2 browse columns?
pub fn has_browse_columns(conn: &Connection) -> Result<bool> {
    let cols = article_columns(conn)?;
    Ok(cols.iter().any(|c| c == "category") && cols.iter().any(|c| c == "letter"))
}

/// Add `category` and `letter` to a version 1 `articles` table and fill `letter`.
fn migrate_v1_articles(conn: &Connection) -> Result<()> {
    let cols = article_columns(conn)?;
    let has = |name: &str| cols.iter().any(|c| c == name);
    if has("category") && has("letter") {
        return Ok(());
    }
    if !has("category") {
        conn.execute_batch(
            "ALTER TABLE articles ADD COLUMN category TEXT NOT NULL DEFAULT 'Other'",
        )?;
    }
    if !has("letter") {
        conn.execute_batch("ALTER TABLE articles ADD COLUMN letter TEXT NOT NULL DEFAULT '#'")?;
    }
    let rows: Vec<(String, String)> = {
        let mut sel = conn.prepare("SELECT id, title FROM articles")?;
        sel.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut upd = conn.prepare("UPDATE articles SET letter = ?1 WHERE id = ?2")?;
    for (id, title) in rows {
        upd.execute(rusqlite::params![title_letter(&title), id])?;
    }
    Ok(())
}

/// Text normalization applied to every indexed title and passage and to every query.
/// Stored in `meta` as `text_normalization`; a documents index without it is
/// re-indexed (see `Library::open`).
pub const TEXT_NORMALIZATION: &str = "nfkc";

/// Unicode NFKC: folds ligatures ("ﬁ" to "fi"), full-width letters, and other
/// compatibility forms, so text from PDFs matches what people type.
pub fn normalize_text(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    if s.is_ascii() {
        return s.to_string();
    }
    s.nfkc().collect()
}

/// Browse letter for a title: its first letter as `A` to `Z` (common Latin accents
/// folded, so "Émile" is `E`), or `#` when it starts with anything else.
pub fn title_letter(title: &str) -> String {
    let Some(c) = title.trim_start().chars().next() else {
        return "#".into();
    };
    let folded = match c {
        'à'..='å' | 'À'..='Å' => 'A',
        'ç' | 'Ç' => 'C',
        'è'..='ë' | 'È'..='Ë' => 'E',
        'ì'..='ï' | 'Ì'..='Ï' => 'I',
        'ñ' | 'Ñ' => 'N',
        'ò'..='ö' | 'ø' | 'Ò'..='Ö' | 'Ø' => 'O',
        'ù'..='ü' | 'Ù'..='Ü' => 'U',
        'ý' | 'ÿ' | 'Ý' => 'Y',
        c => c.to_ascii_uppercase(),
    };
    if folded.is_ascii_uppercase() {
        folded.to_string()
    } else {
        "#".into()
    }
}

/// Normalized category: inner whitespace collapsed, "Other" for none or blank.
pub fn normalize_category(category: Option<&str>) -> String {
    category
        .map(|c| c.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| CATEGORY_OTHER.to_string())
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
        Some(SCHEMA_VERSION) | Some(OLDEST_READABLE_VERSION) => Ok(()),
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
    let title = normalize_text(row.title);
    conn.execute(
        "INSERT INTO articles
             (id, pack, title, source_url, license, credit, origin, weight, category, letter)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        rusqlite::params![
            row.id,
            row.pack,
            title,
            row.source_url,
            row.license,
            row.credit,
            row.origin,
            row.weight,
            normalize_category(row.category),
            title_letter(&title)
        ],
    )
    .with_context(|| format!("inserting article {}", row.id))?;
    let mut ins_p =
        conn.prepare_cached("INSERT INTO passages (article_id, idx, text) VALUES (?1, ?2, ?3)")?;
    let mut ins_f =
        conn.prepare_cached("INSERT INTO passages_fts (rowid, title, text) VALUES (?1, ?2, ?3)")?;
    for (i, text) in passages.iter().enumerate() {
        let text = normalize_text(text);
        ins_p.execute(rusqlite::params![row.id, i as i64, text])?;
        let pid = conn.last_insert_rowid();
        ins_f.execute(rusqlite::params![pid, title, text])?;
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
    /// Browse category; `None` is stored as "Other".
    pub category: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters() {
        assert_eq!(title_letter("water"), "W");
        assert_eq!(title_letter("  Émile"), "E");
        assert_eq!(title_letter("3M respirator"), "#");
        assert_eq!(title_letter("\"Quoted\""), "#");
        assert_eq!(title_letter(""), "#");
        assert_eq!(title_letter("Ωmega"), "#");
    }

    #[test]
    fn categories_default_to_other() {
        assert_eq!(normalize_category(None), "Other");
        assert_eq!(normalize_category(Some("  ")), "Other");
        assert_eq!(normalize_category(Some(" First  aid ")), "First aid");
    }

    #[test]
    fn migrates_v1_documents_index() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta VALUES ('schema_version', '1');
             CREATE TABLE articles (id TEXT PRIMARY KEY, pack TEXT, title TEXT NOT NULL,
                 source_url TEXT, license TEXT, credit TEXT, origin TEXT NOT NULL,
                 weight REAL NOT NULL DEFAULT 1.0);
             INSERT INTO articles (id, title, origin) VALUES ('doc-1', 'notes', 'documents');",
        )
        .unwrap();
        assert!(!has_browse_columns(&conn).unwrap());
        create_documents(&conn).unwrap();
        assert!(has_browse_columns(&conn).unwrap());
        let (cat, letter): (String, String) = conn
            .query_row("SELECT category, letter FROM articles", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((cat.as_str(), letter.as_str()), ("Other", "N"));
        let v: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        // Running it again is a no-op.
        create_documents(&conn).unwrap();
    }
}
