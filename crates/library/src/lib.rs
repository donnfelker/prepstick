//! Library and document search.
//!
//! CONTRACT (owned by the library agent; the server builds against these signatures):
//! - `Library` is `Send + Sync` (connections behind a mutex). Methods block; async
//!   callers use `tokio::task::spawn_blocking` with an `Arc<Library>`.
//! - Two SQLite FTS5 databases: the bundled index (`library/index/library.sqlite`,
//!   opened read-only, may be missing) and the user's documents index
//!   (`data/documents.sqlite`, read-write).
//! - Article ids are URL-safe (`[a-z0-9-]`). Library articles and user documents share
//!   one id space; user documents are prefixed `doc-`.
//!
//! Schema: see [`schema`]. Chunking: see [`chunk`]. Query handling: see [`query`].
//!
//! The bundled index is opened with `SQLITE_OPEN_READ_ONLY` through a
//! `file:...?immutable=1` URI, so SQLite takes no locks and writes no `-wal` or
//! `-shm` files next to it (the stick may be exFAT or write-protected). The index must
//! not change while the app runs. A missing bundled index means zero packs, not an
//! error. The documents index is read-write in WAL mode.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub mod build;
pub mod chunk;
pub mod citations;
pub mod extract;
pub mod query;
pub mod schema;
pub mod tools;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackInfo {
    pub id: String,
    pub name: String,
    /// ISO date the pack was built.
    pub date: String,
    pub article_count: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub article_id: String,
    pub passage: u32,
    pub title: String,
    /// Passage text, or a snippet of it.
    pub text: String,
    pub score: f64,
    /// "library" or "documents".
    pub origin: String,
    pub pack: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Passage {
    pub index: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Article {
    pub id: String,
    pub title: String,
    pub pack: Option<String>,
    /// Original source URL. `None` for user documents.
    pub source_url: Option<String>,
    /// SPDX id or "public-domain".
    pub license: Option<String>,
    /// Required credit line, e.g. for MedlinePlus.
    pub credit: Option<String>,
    pub passages: Vec<Passage>,
}

/// An article's metadata without its passages (cheap; used for citations).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArticleInfo {
    pub id: String,
    pub title: String,
    pub pack: Option<String>,
    pub source_url: Option<String>,
    pub license: Option<String>,
    pub credit: Option<String>,
    /// "library" or "documents".
    pub origin: String,
    pub passage_count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentInfo {
    pub id: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub passage_count: u32,
    pub added_at: String,
}

/// What `sync_documents_report` changed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SyncReport {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    /// (file name, error message) for files that could not be indexed.
    pub failed: Vec<(String, String)>,
}

/// How much passage text search returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitText {
    /// A short snippet around the matched words (for the UI search list).
    Snippet,
    /// The whole passage (for the model).
    Full,
}

pub struct Library {
    bundled: Option<Mutex<Connection>>,
    documents: Mutex<Connection>,
}

/// Prefix of user document ids.
pub const DOC_PREFIX: &str = "doc-";

/// Document id for a file name: `doc-` plus the first 12 hex digits of its SHA-256.
/// Stable across re-indexing, so citations to a changed file keep working.
pub fn document_id(file_name: &str) -> String {
    let digest = Sha256::digest(file_name.as_bytes());
    format!("{DOC_PREFIX}{}", &hex::encode(digest)[..12])
}

impl Library {
    pub fn open(library_index: &Path, documents_index: &Path) -> anyhow::Result<Self> {
        let bundled = if library_index.is_file() {
            let conn = open_read_only(library_index)?;
            schema::check_version(&conn, "the library index")?;
            Some(Mutex::new(conn))
        } else {
            None
        };

        if let Some(parent) = documents_index.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let conn = Connection::open(documents_index)
            .with_context(|| format!("opening {}", documents_index.display()))?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        schema::create_documents(&conn)?;
        Ok(Self {
            bundled,
            documents: Mutex::new(conn),
        })
    }

    /// True when a bundled library index was found.
    pub fn has_bundled_index(&self) -> bool {
        self.bundled.is_some()
    }

    pub fn packs(&self) -> anyhow::Result<Vec<PackInfo>> {
        let Some(b) = &self.bundled else {
            return Ok(Vec::new());
        };
        let conn = lock(b);
        let mut stmt =
            conn.prepare("SELECT id, name, date, article_count FROM packs ORDER BY name, id")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(PackInfo {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    date: r.get(2)?,
                    article_count: r.get::<_, i64>(3)?.max(0) as u64,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Search both indexes and merge by score. Hit text is a snippet.
    /// Any input is accepted; text with no searchable words gives no hits.
    pub fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<SearchHit>> {
        self.search_with(query, limit, HitText::Snippet)
    }

    /// [`Library::search`] with a choice of snippet or full passage text.
    pub fn search_with(
        &self,
        query: &str,
        limit: usize,
        text: HitText,
    ) -> anyhow::Result<Vec<SearchHit>> {
        let Some(expr) = query::to_match_expression(query) else {
            return Ok(Vec::new());
        };
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut hits = Vec::new();
        if let Some(b) = &self.bundled {
            hits.extend(search_db(&lock(b), &expr, limit, text)?);
        }
        hits.extend(search_db(&lock(&self.documents), &expr, limit, text)?);
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        hits.truncate(limit);
        Ok(hits)
    }

    pub fn read_article(&self, id: &str) -> anyhow::Result<Option<Article>> {
        let conn = match self.db_for(id) {
            Some(c) => c,
            None => return Ok(None),
        };
        let conn = lock(conn);
        let info = article_info(&conn, id)?;
        let Some(info) = info else { return Ok(None) };
        let mut stmt =
            conn.prepare("SELECT idx, text FROM passages WHERE article_id = ?1 ORDER BY idx")?;
        let passages = stmt
            .query_map([id], |r| {
                Ok(Passage {
                    index: r.get::<_, i64>(0)? as u32,
                    text: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some(Article {
            id: info.id,
            title: info.title,
            pack: info.pack,
            source_url: info.source_url,
            license: info.license,
            credit: info.credit,
            passages,
        }))
    }

    /// Metadata for one article, without its passages.
    pub fn article_info(&self, id: &str) -> anyhow::Result<Option<ArticleInfo>> {
        match self.db_for(id) {
            Some(c) => article_info(&lock(c), id),
            None => Ok(None),
        }
    }

    /// Chunk and index a file already copied into `data/documents/` (PDF, .txt, .md).
    /// Re-adding a file with the same name replaces its earlier rows.
    pub fn add_document(&self, path: &Path) -> anyhow::Result<DocumentInfo> {
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .context("document path has no file name")?;
        let meta =
            std::fs::metadata(path).with_context(|| format!("could not read {file_name}"))?;
        if !meta.is_file() {
            bail!("{file_name} is not a file");
        }
        let text = extract::extract_text(path)?;
        let passages = chunk::chunk_text(&text);
        let id = document_id(&file_name);
        let title = Path::new(&file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| file_name.clone());
        let added_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let info = DocumentInfo {
            id: id.clone(),
            file_name: file_name.clone(),
            size_bytes: meta.len(),
            passage_count: passages.len() as u32,
            added_at,
        };

        let mut conn = lock(&self.documents);
        let tx = conn.transaction()?;
        schema::delete_article(&tx, &id)?;
        tx.execute(
            "DELETE FROM documents WHERE id = ?1 OR file_name = ?2",
            params![id, file_name],
        )?;
        schema::insert_article(
            &tx,
            &schema::ArticleRow {
                id: &id,
                pack: None,
                title: &title,
                source_url: None,
                license: None,
                credit: None,
                origin: schema::ORIGIN_DOCUMENTS,
                weight: schema::WEIGHT_DOCUMENTS,
            },
            &passages,
        )?;
        tx.execute(
            "INSERT INTO documents (id, file_name, size_bytes, mtime_ns, passage_count, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                file_name,
                meta.len() as i64,
                mtime_ns(&meta),
                passages.len() as i64,
                info.added_at
            ],
        )?;
        tx.commit()?;
        Ok(info)
    }

    /// Index any files in `dir` that are new or changed, and drop rows for files that are gone.
    pub fn sync_documents(&self, dir: &Path) -> anyhow::Result<()> {
        self.sync_documents_report(dir).map(|_| ())
    }

    /// [`Library::sync_documents`], reporting what changed. Files that fail to index
    /// are listed in `failed` and do not stop the sync. A file counts as changed when
    /// its size or modification time differs from the indexed copy. Hidden files
    /// (including macOS `._` files) and unsupported types are ignored.
    pub fn sync_documents_report(&self, dir: &Path) -> anyhow::Result<SyncReport> {
        let mut report = SyncReport::default();
        let mut present: Vec<(String, PathBuf, std::fs::Metadata)> = Vec::new();
        if dir.is_dir() {
            for entry in
                std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?
            {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || !extract::is_supported(&name) {
                    continue;
                }
                let Ok(meta) = entry.metadata() else { continue };
                if meta.is_file() {
                    present.push((name, entry.path(), meta));
                }
            }
        }
        present.sort_by(|a, b| a.0.cmp(&b.0));

        let indexed: Vec<(String, String, i64, i64)> = {
            let conn = lock(&self.documents);
            let mut stmt =
                conn.prepare("SELECT id, file_name, size_bytes, mtime_ns FROM documents")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<rusqlite::Result<_>>()?
        };

        let names: HashSet<&str> = present.iter().map(|p| p.0.as_str()).collect();
        for (id, file_name, _, _) in &indexed {
            if !names.contains(file_name.as_str()) {
                self.remove_document(id)?;
                report.removed.push(file_name.clone());
            }
        }

        for (name, path, meta) in &present {
            let existing = indexed.iter().find(|i| &i.1 == name);
            if let Some((_, _, size, mtime)) = existing
                && *size == meta.len() as i64
                && *mtime == mtime_ns(meta)
            {
                continue;
            }
            match self.add_document(path) {
                Ok(_) if existing.is_some() => report.updated.push(name.clone()),
                Ok(_) => report.added.push(name.clone()),
                Err(e) => report.failed.push((name.clone(), format!("{e:#}"))),
            }
        }
        Ok(report)
    }

    pub fn list_documents(&self) -> anyhow::Result<Vec<DocumentInfo>> {
        let conn = lock(&self.documents);
        let mut stmt = conn.prepare(
            "SELECT id, file_name, size_bytes, passage_count, added_at FROM documents
             ORDER BY added_at DESC, file_name",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(DocumentInfo {
                    id: r.get(0)?,
                    file_name: r.get(1)?,
                    size_bytes: r.get::<_, i64>(2)?.max(0) as u64,
                    passage_count: r.get::<_, i64>(3)?.max(0) as u32,
                    added_at: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// One document's info, or `None` when the id is unknown.
    pub fn document(&self, id: &str) -> anyhow::Result<Option<DocumentInfo>> {
        Ok(self.list_documents()?.into_iter().find(|d| d.id == id))
    }

    /// Removes the index rows; the caller deletes the file.
    /// Unknown ids are a no-op (deleting twice is fine).
    pub fn remove_document(&self, id: &str) -> anyhow::Result<()> {
        let mut conn = lock(&self.documents);
        let tx = conn.transaction()?;
        schema::delete_article(&tx, id)?;
        tx.execute("DELETE FROM documents WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    fn db_for(&self, id: &str) -> Option<&Mutex<Connection>> {
        if id.starts_with(DOC_PREFIX) {
            Some(&self.documents)
        } else {
            self.bundled.as_ref()
        }
    }
}

fn lock(m: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    // A panic while holding the lock leaves SQLite itself consistent; keep going.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn mtime_ns(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn article_info(conn: &Connection, id: &str) -> Result<Option<ArticleInfo>> {
    Ok(conn
        .query_row(
            "SELECT a.id, a.title, a.pack, a.source_url, a.license, a.credit, a.origin,
                    (SELECT COUNT(*) FROM passages p WHERE p.article_id = a.id)
             FROM articles a WHERE a.id = ?1",
            [id],
            |r| {
                Ok(ArticleInfo {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    pack: r.get(2)?,
                    source_url: r.get(3)?,
                    license: r.get(4)?,
                    credit: r.get(5)?,
                    origin: r.get(6)?,
                    passage_count: r.get::<_, i64>(7)?.max(0) as u32,
                })
            },
        )
        .optional()?)
}

/// Top passages from one database. BM25 picks a candidate set (oversampled so the
/// source weight can reorder it), then the score is `-bm25 * weight` (higher is better).
fn search_db(conn: &Connection, expr: &str, limit: usize, text: HitText) -> Result<Vec<SearchHit>> {
    let text_col = match text {
        HitText::Snippet => "m.snip",
        HitText::Full => "p.text",
    };
    let sql = format!(
        "SELECT p.article_id, p.idx, a.title, {text_col}, -m.r * a.weight AS score, a.origin, a.pack
         FROM (SELECT rowid AS pid, bm25(passages_fts, 2.0, 1.0) AS r,
                      snippet(passages_fts, 1, '', '', '…', 40) AS snip
               FROM passages_fts WHERE passages_fts MATCH ?1 ORDER BY r LIMIT ?2) m
         JOIN passages p ON p.pid = m.pid
         JOIN articles a ON a.id = p.article_id
         ORDER BY score DESC LIMIT ?3"
    );
    let candidates = (limit.saturating_mul(4)).max(20) as i64;
    let mut stmt = conn.prepare_cached(&sql)?;
    let hits = stmt
        .query_map(params![expr, candidates, limit as i64], |r| {
            Ok(SearchHit {
                article_id: r.get(0)?,
                passage: r.get::<_, i64>(1)? as u32,
                title: r.get(2)?,
                text: r.get(3)?,
                score: r.get(4)?,
                origin: r.get(5)?,
                pack: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(hits)
}

/// Open an index read-only and immutable. Falls back to a plain read-only open if
/// the URI form fails (for example an unusual path).
fn open_read_only(path: &Path) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let uri = immutable_uri(path);
    let conn = match Connection::open_with_flags(&uri, flags) {
        Ok(c) => c,
        Err(_) => Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| format!("opening {}", path.display()))?,
    };
    Ok(conn)
}

/// `file:` URI for a path with `immutable=1`, percent-encoding anything unusual.
pub(crate) fn immutable_uri(path: &Path) -> String {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut s = abs.to_string_lossy().replace('\\', "/");
    if let Some(rest) = s.strip_prefix("//?/") {
        s = rest.to_string();
    }
    let mut out = String::from("file:");
    if !s.starts_with('/') {
        out.push('/'); // Windows drive path: file:/C:/...
    }
    for b in s.bytes() {
        let c = b as char;
        if c.is_ascii_alphanumeric() || matches!(c, '/' | ':' | '-' | '_' | '.' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out.push_str("?mode=ro&immutable=1");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_is_send_and_sync() {
        fn check<T: Send + Sync>() {}
        check::<Library>();
    }

    #[test]
    fn document_ids_are_url_safe_and_stable() {
        let a = document_id("Field Manual.pdf");
        assert_eq!(a, document_id("Field Manual.pdf"));
        assert!(a.starts_with("doc-"));
        assert_eq!(a.len(), 16);
        assert!(
            a.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        );
        assert_ne!(a, document_id("other.pdf"));
    }

    #[test]
    fn uri_encodes_odd_characters() {
        let u = immutable_uri(Path::new("/Volumes/PREP STICK/library#1/index?.sqlite"));
        assert_eq!(
            u,
            "file:/Volumes/PREP%20STICK/library%231/index%3F.sqlite?mode=ro&immutable=1"
        );
    }
}
