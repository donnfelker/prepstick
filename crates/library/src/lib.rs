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

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub mod build;
pub mod chunk;
pub mod citations;
pub mod embed;
pub mod extract;
pub mod hazards;
pub mod hybrid;
pub mod query;
pub mod schema;
pub mod tools;
pub mod vectors;

pub use embed::{EmbedSpec, Embedder};
pub use hybrid::HybridConfig;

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
    /// PDF page (1-based) of the article's original where this passage starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Pictures from the original page shown with this passage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PassageImage>,
}

/// A picture kept from an article's original web page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassageImage {
    /// Relative to the pack folder: `images/<file>`.
    pub path: String,
    /// Alt text from the original page; empty for a decorative picture.
    pub alt: String,
    /// Shown before this paragraph of the passage text (paragraphs are separated by a
    /// blank line); the paragraph count means after the last one.
    pub at: u32,
}

/// The source file an article was made from, kept in its pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Original {
    pub pack: String,
    /// Relative to the pack folder: `originals/<file>.pdf`.
    pub path: String,
    /// File type: "pdf".
    pub kind: String,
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
    /// The source file kept on the stick, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<Original>,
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
    /// Browse category. "Other" when the source gave none (and for user documents).
    pub category: Option<String>,
}

/// Pseudo pack id for browsing the user's documents.
pub const DOCUMENTS_PACK: &str = "documents";
/// Browse page size when `ArticleQuery::limit` is 0.
pub const BROWSE_DEFAULT_LIMIT: u64 = 100;
/// Largest browse page.
pub const BROWSE_MAX_LIMIT: u64 = 500;

/// One browse category in one pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryInfo {
    /// Pack id, or "documents" for the user's documents.
    pub pack: String,
    /// Category name; "Other" for articles with none.
    pub name: String,
    pub article_count: u64,
}

/// Filters for [`Library::list_articles`]. Every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArticleQuery {
    /// Pack id. `None` lists every bundled pack; "documents" lists user documents.
    pub pack: Option<String>,
    pub category: Option<String>,
    /// "A" to "Z" (any case) or "#" for titles that start with anything else.
    pub letter: Option<String>,
    /// Case-insensitive title prefix.
    pub title_prefix: Option<String>,
    pub offset: u64,
    /// 0 means [`BROWSE_DEFAULT_LIMIT`]; capped at [`BROWSE_MAX_LIMIT`].
    pub limit: u64,
}

/// One page of [`Library::list_articles`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArticlePage {
    /// Matching articles across all pages.
    pub total: u64,
    pub articles: Vec<ArticleInfo>,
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
    /// The bundled index has the schema v2 browse columns and `browse_counts`.
    bundled_browse: bool,
    /// The bundled index has the schema v3 originals, pages, and pictures.
    bundled_originals: bool,
    /// `meta.built_at` and passage count of the bundled index (vector files must match).
    bundled_identity: Option<(Option<String>, u64)>,
    /// In a bundled index with a reference pack ([`hybrid::REFERENCE_PACKS`]) whose
    /// passages all come after the other packs': the last passage id of the other
    /// packs. Keyword search then ranks the two groups apart ([`Library::bundled_bm25`]).
    reference_from: Option<i64>,
    documents: Mutex<Connection>,
    /// Hybrid search state (see [`hybrid`]).
    hybrid: RwLock<HybridState>,
    /// User document vectors for the current model, loaded on first use.
    doc_vectors: Mutex<Option<Arc<DocVectors>>>,
    /// The last query and its embedding (search_library often runs the same query twice).
    last_query: Mutex<Option<(String, Vec<f32>)>>,
    /// Passage counts of MATCH parts in the bundled index, which never changes while
    /// the app runs (see [`Library::bundled_part_count`]).
    part_counts: Mutex<std::collections::HashMap<String, PartCount>>,
}

/// A cached passage count of one MATCH part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PartCount {
    Exact(u64),
    /// Counting stopped here: the part is in at least this many passages.
    AtLeast(u64),
}

/// A bundled index with at least this many passages leaves very common words out of
/// the BM25 candidate search ([`COMMON_PART_SHARE`]). Essentials (about 480,000
/// passages) is searched exactly as before; Essentials with the Full Wikipedia pack
/// (11.6 million) is not. See `docs/decisions/2026-11-14-library-search-large-index.md`.
pub const COMMON_PRUNE_MIN_PASSAGES: u64 = 2_000_000;
/// In such an index a MATCH part found in more than this share of passages is left
/// out of the candidate search. When every part is that common, the candidates are the
/// first matches instead of the best ([`Candidates::First`]). The words still count in
/// the ranking ([`query::Query::coverage`]).
pub const COMMON_PART_SHARE: f64 = 0.01;
/// Cached part counts before the cache is cleared.
const PART_COUNT_CACHE_MAX: usize = 100_000;

/// User document vectors: (passage rowid, unit vector).
type DocVectors = Vec<(i64, Vec<f32>)>;

#[derive(Default)]
struct HybridState {
    config: HybridConfig,
    /// Vectors for the bundled library.
    vectors: Option<Arc<vectors::VectorIndex>>,
    /// The running embedding engine and its model.
    embedder: Option<(EmbedSpec, Arc<dyn Embedder>)>,
}

/// What hybrid search is using right now (for logs, status, and the benchmark).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HybridStatus {
    pub enabled: bool,
    /// Model id of the bundled library's vector file, when one is loaded.
    pub library_vectors: Option<String>,
    pub library_vector_count: u64,
    /// Model id of the embedding engine, when one is set.
    pub embedder: Option<String>,
    /// Searches use vectors (enabled and an embedding engine is set).
    pub active: bool,
    pub config: HybridConfig,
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
        let (bundled, bundled_browse, bundled_originals, bundled_identity, reference_from) =
            if library_index.is_file() {
                let conn = open_read_only(library_index)?;
                schema::check_version(&conn, "the library index")?;
                let browse = schema::has_browse_columns(&conn)?;
                let originals = schema::has_original_columns(&conn)?;
                let built_at: Option<String> = conn
                    .query_row("SELECT value FROM meta WHERE key = 'built_at'", [], |r| {
                        r.get(0)
                    })
                    .optional()?;
                // Written by the builder since 2026-11-14; older indexes are counted.
                let stored: Option<i64> = conn
                    .query_row(
                        "SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'passage_count'",
                        [],
                        |r| r.get(0),
                    )
                    .optional()?;
                let passages: i64 = match stored {
                    Some(n) => n,
                    None => conn.query_row("SELECT COUNT(*) FROM passages", [], |r| r.get(0))?,
                };
                let reference = reference_boundary(&conn).unwrap_or_else(|e| {
                    tracing::warn!("reading the library's pack ranges failed: {e:#}");
                    None
                });
                (
                    Some(Mutex::new(conn)),
                    browse,
                    originals,
                    Some((built_at, passages.max(0) as u64)),
                    reference,
                )
            } else {
                (None, false, false, None, None)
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
        hybrid::create_doc_vectors(&conn)?;
        if schema::text_normalization(&conn).as_deref() != Some(schema::TEXT_NORMALIZATION) {
            // Indexed before NFKC normalization: drop the rows so the next
            // `sync_documents` re-indexes every file from `data/documents/`.
            clear_documents(&conn)?;
            schema::set_text_normalization(&conn)?;
        }
        Ok(Self {
            bundled,
            bundled_browse,
            bundled_originals,
            bundled_identity,
            reference_from,
            documents: Mutex::new(conn),
            hybrid: RwLock::new(HybridState::default()),
            doc_vectors: Mutex::new(None),
            last_query: Mutex::new(None),
            part_counts: Mutex::new(std::collections::HashMap::new()),
        })
    }

    /// Passages of the bundled index matching one MATCH part, cached.
    fn bundled_part_count(&self, conn: &Connection, part: &str) -> u64 {
        match self.bundled_part_count_upto(conn, part, None) {
            PartCount::Exact(n) | PartCount::AtLeast(n) => n,
        }
    }

    /// [`Library::bundled_part_count`] that may stop counting after `cap` passages
    /// (a part over the pruning limit needs no exact count).
    fn bundled_part_count_upto(
        &self,
        conn: &Connection,
        part: &str,
        cap: Option<u64>,
    ) -> PartCount {
        match lock_any(&self.part_counts).get(part) {
            Some(PartCount::Exact(n)) => return PartCount::Exact(*n),
            Some(PartCount::AtLeast(n)) if cap.is_some_and(|c| *n >= c) => {
                return PartCount::AtLeast(*n);
            }
            _ => {}
        }
        let n = match cap {
            Some(c) => conn
                .prepare_cached(
                    "SELECT COUNT(*) FROM (SELECT 1 FROM passages_fts WHERE passages_fts MATCH ?1 LIMIT ?2)",
                )
                .and_then(|mut s| s.query_row(params![part, c as i64], |r| r.get::<_, i64>(0))),
            None => conn
                .prepare_cached("SELECT COUNT(*) FROM passages_fts WHERE passages_fts MATCH ?1")
                .and_then(|mut s| s.query_row([part], |r| r.get::<_, i64>(0))),
        }
        .unwrap_or(0)
        .max(0) as u64;
        let found = match cap {
            Some(c) if n >= c => PartCount::AtLeast(n),
            _ => PartCount::Exact(n),
        };
        let mut cache = lock_any(&self.part_counts);
        if cache.len() >= PART_COUNT_CACHE_MAX {
            cache.clear();
        }
        cache.insert(part.to_string(), found);
        found
    }

    /// The MATCH expression for the bundled index: every part, or in a large index
    /// ([`COMMON_PRUNE_MIN_PASSAGES`]) the parts that are not very common. Scoring
    /// BM25 over every passage with a word like "use" (2.3 million in the Full
    /// Wikipedia index) took seconds; counting a word's passages takes milliseconds.
    /// When every part is common ("the", "is it"), the second value is
    /// [`Candidates::First`]: the candidates are the first matches, not the best.
    fn bundled_expression(&self, conn: &Connection, parts: &[String]) -> (String, Candidates) {
        let total = self.bundled_identity.as_ref().map_or(0, |(_, n)| *n);
        if total < COMMON_PRUNE_MIN_PASSAGES {
            return (parts.join(" OR "), Candidates::Best);
        }
        let cap = (total as f64 * COMMON_PART_SHARE) as u64 + 1;
        let mut counts: Vec<u64> = Vec::with_capacity(parts.len());
        for (i, p) in parts.iter().enumerate() {
            // A prefix form matches every passage its word does: when the word is
            // already common, so is the prefix, and FTS5 would merge the doclists of
            // every word with that prefix just to count them (0.7 s for "ones"*).
            let base = p.strip_suffix('*');
            let common_base = base.and_then(|b| {
                parts[..i]
                    .iter()
                    .position(|q| q == b)
                    .filter(|&j| counts[j] >= cap)
            });
            counts.push(match common_base {
                Some(j) => counts[j],
                None => match self.bundled_part_count_upto(conn, p, Some(cap)) {
                    PartCount::Exact(n) | PartCount::AtLeast(n) => n,
                },
            });
        }
        match kept_parts(&counts, total) {
            Some(kept) => (
                kept.into_iter()
                    .map(|i| parts[i].as_str())
                    .collect::<Vec<_>>()
                    .join(" OR "),
                Candidates::Best,
            ),
            // One part: an OR of several huge doclists costs more to merge (0.43 s
            // for "the of and" against 0.16 s for "the"). The longest word is
            // the likeliest to be the rarest; the others still count in the ranking.
            None => (
                parts
                    .iter()
                    .filter(|p| !p.ends_with('*'))
                    .max_by_key(|p| p.chars().count())
                    .unwrap_or(&parts[0])
                    .clone(),
                Candidates::First,
            ),
        }
    }

    /// BM25 hits from the bundled index. With a reference pack after the other packs
    /// ([`Library::reference_from`]), each group of rows gets its own candidate search
    /// (same expression, [`Library::bundled_expression`]), so Wikipedia passages never
    /// fill the emergency packs' candidate places. Both lists come back together;
    /// `hybrid::fuse` and the pack weight rank them apart. Every part in the emergency
    /// rows was tried too: FTS5 still reads a common word's whole doclist for its
    /// BM25 statistics, so it was no faster than the large index (p50 358 ms).
    fn bundled_bm25(
        &self,
        conn: &Connection,
        parts: &[String],
        terms: &query::Query,
        limit: usize,
        text: HitText,
    ) -> Result<Vec<RawHit>> {
        let (expr, pick) = self.bundled_expression(conn, parts);
        // The first matches are the emergency packs' anyway (index order), and each
        // search reads a common word's whole doclist for BM25 (0.16 s for "the").
        let (Some(b), Candidates::Best) = (self.reference_from, pick) else {
            return search_db(conn, &expr, terms, limit, text, pick, Rows::All);
        };
        let mut hits = search_db(conn, &expr, terms, limit, text, pick, Rows::UpTo(b))?;
        hits.extend(search_db(
            conn,
            &expr,
            terms,
            limit,
            text,
            pick,
            Rows::After(b),
        )?);
        Ok(hits)
    }

    /// Load the bundled library's vector file. It must have been built from this
    /// index (same `built_at` and passage count); anything else is refused, since its
    /// passage ids would point at the wrong passages.
    pub fn attach_vectors(&self, path: &Path) -> anyhow::Result<vectors::VectorMeta> {
        let Some((built_at, passages)) = &self.bundled_identity else {
            bail!("there is no bundled library index to attach vectors to");
        };
        let index = vectors::VectorIndex::open(path)?;
        let meta = index.meta().clone();
        if meta.index_built_at != *built_at || meta.index_passages != Some(*passages) {
            bail!(
                "{} was built for another library index (built {:?} with {:?} passages; this one {:?} with {passages})",
                path.display(),
                meta.index_built_at,
                meta.index_passages,
                built_at
            );
        }
        if let Some((spec, _)) = &self.hybrid_read().embedder
            && spec.model_sha256 != meta.model.model_sha256
        {
            bail!(
                "{} was made with {}, but the embedding engine runs {}",
                path.display(),
                meta.model.model_id,
                spec.model_id
            );
        }
        self.hybrid_write().vectors = Some(Arc::new(index));
        Ok(meta)
    }

    /// Use `embedder` (a running engine for `spec`'s model) for hybrid search.
    /// Refused when the library's vectors were made with another model: mixing models
    /// gives meaningless similarities.
    pub fn set_embedder(&self, spec: EmbedSpec, embedder: Arc<dyn Embedder>) -> anyhow::Result<()> {
        let mut h = self.hybrid_write();
        if let Some(v) = &h.vectors {
            let m = &v.meta().model;
            if m.model_sha256 != spec.model_sha256 || m.dims != spec.dims {
                bail!(
                    "the library vectors were made with {} ({}), not {} ({})",
                    m.model_id,
                    m.model_sha256,
                    spec.model_id,
                    spec.model_sha256
                );
            }
        }
        h.embedder = Some((spec, embedder));
        drop(h);
        self.forget_doc_vectors();
        lock_any(&self.last_query).take();
        Ok(())
    }

    /// Stop using the embedding engine (it stopped or is restarting). Search is BM25.
    pub fn clear_embedder(&self) {
        self.hybrid_write().embedder = None;
        lock_any(&self.last_query).take();
    }

    pub fn set_hybrid_config(&self, config: HybridConfig) {
        self.hybrid_write().config = config;
        lock_any(&self.last_query).take();
    }

    pub fn hybrid_config(&self) -> HybridConfig {
        self.hybrid_read().config
    }

    pub fn hybrid_status(&self) -> HybridStatus {
        let h = self.hybrid_read();
        HybridStatus {
            enabled: h.config.enabled,
            library_vectors: h.vectors.as_ref().map(|v| v.meta().model.model_id.clone()),
            library_vector_count: h.vectors.as_ref().map_or(0, |v| v.len() as u64),
            embedder: h.embedder.as_ref().map(|(s, _)| s.model_id.clone()),
            active: h.config.enabled && h.embedder.is_some(),
            config: h.config,
        }
    }

    /// The model the library's vector file was made with, if one is loaded.
    pub fn vector_model(&self) -> Option<EmbedSpec> {
        self.hybrid_read()
            .vectors
            .as_ref()
            .map(|v| v.meta().model.clone())
    }

    /// Embed user document passages that have no vector for the current model yet.
    /// Returns how many were embedded. Does nothing without an embedding engine.
    /// The documents lock is not held while the engine works.
    pub fn embed_missing_documents(&self) -> anyhow::Result<usize> {
        const BATCH: usize = 16;
        let Some((spec, embedder)) = self.hybrid_read().embedder.clone() else {
            return Ok(0);
        };
        hybrid::prune_doc_vectors(&lock(&self.documents), &spec.model_id)?;
        let total: i64 =
            lock(&self.documents).query_row("SELECT COUNT(*) FROM passages", [], |r| r.get(0))?;
        let mut done = 0usize;
        // Each pass stores or skips every row it read, so this ends; the cap is a guard.
        for _ in 0..(total.max(0) as usize / BATCH + 2) {
            let batch = hybrid::missing_doc_vectors(&lock(&self.documents), &spec.model_id, BATCH)?;
            if batch.is_empty() {
                break;
            }
            let texts: Vec<String> = batch
                .iter()
                .map(|(_, title, text)| spec.document_text(title, text))
                .collect();
            let vecs = embed::embed_fitting(embedder.as_ref(), &texts)?;
            if vecs.iter().any(|v| v.len() != spec.dims) {
                bail!(
                    "the embedding engine returned vectors of the wrong size (expected {})",
                    spec.dims
                );
            }
            let conn = lock(&self.documents);
            for ((pid, _, text), v) in batch.iter().zip(&vecs) {
                if hybrid::store_doc_vector(&conn, *pid, text, &spec.model_id, v)? {
                    done += 1;
                }
            }
            drop(conn);
            self.forget_doc_vectors();
        }
        Ok(done)
    }

    fn hybrid_read(&self) -> std::sync::RwLockReadGuard<'_, HybridState> {
        self.hybrid.read().unwrap_or_else(|e| e.into_inner())
    }

    fn hybrid_write(&self) -> std::sync::RwLockWriteGuard<'_, HybridState> {
        self.hybrid.write().unwrap_or_else(|e| e.into_inner())
    }

    fn forget_doc_vectors(&self) {
        lock_any(&self.doc_vectors).take();
    }

    /// The query's embedding, or `None` (hybrid off, no engine, or the engine failed:
    /// search then falls back to BM25).
    fn query_vector(&self, query: &str) -> Option<Vec<f32>> {
        let (spec, embedder) = {
            let h = self.hybrid_read();
            if !h.config.enabled {
                return None;
            }
            h.embedder.clone()?
        };
        if let Some((q, v)) = &*lock_any(&self.last_query)
            && q == query
        {
            return Some(v.clone());
        }
        match embed::embed_fitting(embedder.as_ref(), &[spec.query_text(query)]) {
            Ok(mut v) if v.len() == 1 && v[0].len() == spec.dims => {
                let v = v.remove(0);
                *lock_any(&self.last_query) = Some((query.to_string(), v.clone()));
                Some(v)
            }
            Ok(_) => {
                tracing::warn!(
                    "the embedding engine returned a wrong-sized vector; using keyword search"
                );
                None
            }
            Err(e) => {
                tracing::warn!("embedding the query failed; using keyword search: {e:#}");
                None
            }
        }
    }

    /// Vector candidates among user documents.
    fn doc_vector_hits(&self, model: &str, dims: usize, q: &[f32], k: usize) -> Vec<(i64, f32)> {
        let cached = lock_any(&self.doc_vectors).clone();
        let vecs = match cached {
            Some(v) => v,
            None => match hybrid::load_doc_vectors(&lock(&self.documents), model, dims) {
                Ok(v) => {
                    let v = Arc::new(v);
                    *lock_any(&self.doc_vectors) = Some(v.clone());
                    v
                }
                Err(e) => {
                    tracing::warn!("reading document vectors failed: {e:#}");
                    return Vec::new();
                }
            },
        };
        hybrid::search_doc_vectors(&vecs, q, k)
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
        let parts = query::match_parts(query);
        if parts.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let expr = parts.join(" OR ");
        let terms = query::analyze(query);
        let qv = self.query_vector(query);
        let (cfg, lib_vectors, spec) = {
            let h = self.hybrid_read();
            (
                h.config,
                h.vectors.clone(),
                h.embedder.as_ref().map(|(s, _)| s.clone()),
            )
        };
        let (Some(qv), Some(spec)) = (qv, spec) else {
            let library = match &self.bundled {
                Some(b) => {
                    let conn = lock(b);
                    self.bundled_bm25(&conn, &parts, &terms, limit, text)?
                }
                None => Vec::new(),
            };
            let documents = search_db(
                &lock(&self.documents),
                &expr,
                &terms,
                limit,
                text,
                Candidates::Best,
                Rows::All,
            )?;
            return Ok(merge_hits(library, documents, limit, &cfg));
        };

        // Hybrid: fuse each database's BM25 list with its vector candidates.
        let k = cfg.vector_candidates.max(limit);
        let library = match &self.bundled {
            Some(b) => {
                // Three times the candidates, so each pack group keeps up to k (`hybrid::fuse`).
                let vec_hits = lib_vectors
                    .map(|v| v.search(&qv, k * 3))
                    .unwrap_or_default();
                let conn = lock(b);
                let bm25 = bm25_ranked(self.bundled_bm25(&conn, &parts, &terms, limit, text)?);
                fuse_db(&conn, bm25, &vec_hits, text, &cfg, k)?
            }
            None => Vec::new(),
        };
        let doc_hits = self.doc_vector_hits(&spec.model_id, spec.dims, &qv, k);
        let documents = {
            let conn = lock(&self.documents);
            let bm25 = bm25_ranked(search_db(
                &conn,
                &expr,
                &terms,
                limit,
                text,
                Candidates::Best,
                Rows::All,
            )?);
            fuse_db(&conn, bm25, &doc_hits, text, &cfg, k)?
        };
        Ok(merge_ranked(library, documents, limit))
    }

    pub fn read_article(&self, id: &str) -> anyhow::Result<Option<Article>> {
        let conn = match self.db_for(id) {
            Some(c) => c,
            None => return Ok(None),
        };
        let conn = lock(conn);
        let info = article_info(&conn, id, self.browse_for(id))?;
        let Some(info) = info else { return Ok(None) };
        let originals = self.originals_for(id);
        let sql = if originals {
            "SELECT idx, text, page, pid FROM passages WHERE article_id = ?1 ORDER BY idx"
        } else {
            "SELECT idx, text, NULL, pid FROM passages WHERE article_id = ?1 ORDER BY idx"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map([id], |r| {
                Ok((
                    Passage {
                        index: r.get::<_, i64>(0)? as u32,
                        text: r.get(1)?,
                        page: r
                            .get::<_, Option<i64>>(2)?
                            .and_then(|p| u32::try_from(p).ok()),
                        images: Vec::new(),
                    },
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let mut passages = Vec::with_capacity(rows.len());
        if originals {
            let mut img = conn.prepare_cached(
                "SELECT path, alt, at FROM passage_images WHERE pid = ?1 ORDER BY ord",
            )?;
            for (mut p, pid) in rows {
                p.images = img
                    .query_map([pid], |r| {
                        Ok(PassageImage {
                            path: r.get(0)?,
                            alt: r.get(1)?,
                            at: r.get::<_, i64>(2)?.max(0) as u32,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                passages.push(p);
            }
        } else {
            passages.extend(rows.into_iter().map(|(p, _)| p));
        }
        let original = if originals {
            original_of(&conn, id)?
        } else {
            None
        };
        Ok(Some(Article {
            id: info.id,
            title: info.title,
            pack: info.pack,
            source_url: info.source_url,
            license: info.license,
            credit: info.credit,
            passages,
            original,
        }))
    }

    /// The source file kept on the stick for an article, if any.
    pub fn original(&self, id: &str) -> anyhow::Result<Option<Original>> {
        if !self.originals_for(id) {
            return Ok(None);
        }
        let Some(conn) = self.db_for(id) else {
            return Ok(None);
        };
        original_of(&lock(conn), id)
    }

    /// The PDF page a passage starts on, when the article has a paged original.
    pub fn passage_page(&self, id: &str, passage: u32) -> anyhow::Result<Option<u32>> {
        if !self.originals_for(id) {
            return Ok(None);
        }
        let Some(conn) = self.db_for(id) else {
            return Ok(None);
        };
        let page: Option<Option<i64>> = lock(conn)
            .query_row(
                "SELECT page FROM passages WHERE article_id = ?1 AND idx = ?2",
                params![id, passage as i64],
                |r| r.get(0),
            )
            .optional()?;
        Ok(page.flatten().and_then(|p| u32::try_from(p).ok()))
    }

    /// How many passages (bundled library plus user documents) contain each word, and
    /// the total passage count. Words go through the index's own tokenizer (porter
    /// stemming), so "waters" counts passages with "water". Used to weight answer
    /// words by rarity when deciding sources (see `citations`).
    pub fn word_frequencies(&self, words: &[String]) -> anyhow::Result<(u64, Vec<u64>)> {
        let mut total = 0u64;
        let mut counts = vec![0u64; words.len()];
        let clean = |w: &str| -> String { w.chars().filter(|c| c.is_alphanumeric()).collect() };
        if let (Some(b), Some((_, n))) = (&self.bundled, &self.bundled_identity) {
            // The bundled index never changes: its total is known from `open`, and
            // word counts are cached (an 11 million passage index makes each count
            // cost milliseconds, and an answer has dozens of words).
            let conn = lock(b);
            total += n;
            for (i, w) in words.iter().enumerate() {
                let c = clean(w);
                if !c.is_empty() {
                    counts[i] += self.bundled_part_count(&conn, &format!("\"{c}\""));
                }
            }
        }
        {
            let conn = lock(&self.documents);
            total +=
                conn.query_row("SELECT COUNT(*) FROM passages", [], |r| r.get::<_, i64>(0))? as u64;
            let mut stmt = conn
                .prepare_cached("SELECT COUNT(*) FROM passages_fts WHERE passages_fts MATCH ?1")?;
            for (i, w) in words.iter().enumerate() {
                let clean = clean(w);
                if clean.is_empty() {
                    continue;
                }
                let n: i64 = stmt
                    .query_row([format!("\"{clean}\"")], |r| r.get(0))
                    .unwrap_or(0);
                counts[i] += n.max(0) as u64;
            }
        }
        Ok((total, counts))
    }

    /// Metadata for one article, without its passages.
    pub fn article_info(&self, id: &str) -> anyhow::Result<Option<ArticleInfo>> {
        match self.db_for(id) {
            Some(c) => article_info(&lock(c), id, self.browse_for(id)),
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
        // User text is never read for page or picture markers.
        let passages: Vec<chunk::Chunk> = chunk::chunk_text(&text)
            .into_iter()
            .map(|text| chunk::Chunk {
                text,
                page: None,
                images: Vec::new(),
            })
            .collect();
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
        hybrid::delete_doc_vectors(&tx, &id)?;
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
                category: None,
                original: None,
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
        drop(conn);
        self.forget_doc_vectors();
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
        hybrid::delete_doc_vectors(&tx, id)?;
        schema::delete_article(&tx, id)?;
        tx.execute("DELETE FROM documents WHERE id = ?1", [id])?;
        tx.commit()?;
        drop(conn);
        self.forget_doc_vectors();
        Ok(())
    }

    /// Pack ids, categories with counts, sorted by pack then category name ("Other"
    /// last). `pack = None` lists every bundled pack; `Some("documents")` lists the
    /// user's documents (all in "Other").
    pub fn categories(&self, pack: Option<&str>) -> anyhow::Result<Vec<CategoryInfo>> {
        let map = |r: &rusqlite::Row<'_>| {
            Ok(CategoryInfo {
                pack: r.get(0)?,
                name: r.get(1)?,
                article_count: r.get::<_, i64>(2)?.max(0) as u64,
            })
        };
        if pack == Some(DOCUMENTS_PACK) {
            let conn = lock(&self.documents);
            let mut stmt = conn.prepare_cached(
                "SELECT ?1, category, COUNT(*) FROM articles GROUP BY category
                 ORDER BY category = 'Other', category COLLATE NOCASE",
            )?;
            return Ok(stmt
                .query_map([DOCUMENTS_PACK], map)?
                .collect::<rusqlite::Result<Vec<_>>>()?);
        }
        let Some(b) = &self.bundled else {
            return Ok(Vec::new());
        };
        let conn = lock(b);
        let sql = if self.bundled_browse {
            "SELECT pack, category, SUM(n) FROM browse_counts WHERE (?1 IS NULL OR pack = ?1)
             GROUP BY pack, category
             ORDER BY pack, category = 'Other', category COLLATE NOCASE"
        } else {
            "SELECT pack, 'Other', COUNT(*) FROM articles WHERE (?1 IS NULL OR pack = ?1)
             GROUP BY pack ORDER BY pack"
        };
        let mut stmt = conn.prepare_cached(sql)?;
        Ok(stmt
            .query_map([pack], map)?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Article counts per browse letter (`A` to `Z`, `#`), only letters with articles.
    /// Same `pack` rules as [`Library::categories`].
    pub fn letter_counts(
        &self,
        pack: Option<&str>,
        category: Option<&str>,
    ) -> anyhow::Result<BTreeMap<String, u64>> {
        let rows: Vec<(String, i64)> = if pack == Some(DOCUMENTS_PACK) {
            let conn = lock(&self.documents);
            let mut stmt = conn.prepare_cached(
                "SELECT letter, COUNT(*) FROM articles WHERE (?1 IS NULL OR category = ?1)
                 GROUP BY letter",
            )?;
            stmt.query_map([category], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        } else {
            let Some(b) = &self.bundled else {
                return Ok(BTreeMap::new());
            };
            let conn = lock(b);
            if self.bundled_browse {
                let mut stmt = conn.prepare_cached(
                    "SELECT letter, SUM(n) FROM browse_counts
                     WHERE (?1 IS NULL OR pack = ?1) AND (?2 IS NULL OR category = ?2)
                     GROUP BY letter",
                )?;
                stmt.query_map(params![pack, category], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            } else {
                legacy_rows(&conn, pack, category)?
                    .into_iter()
                    .map(|i| (schema::title_letter(&i.title), 1))
                    .collect()
            }
        };
        let mut out = BTreeMap::new();
        for (letter, n) in rows {
            if n > 0 {
                *out.entry(letter).or_insert(0) += n as u64;
            }
        }
        Ok(out)
    }

    /// One page of articles for the browse view, sorted by letter (`#` first, then
    /// `A` to `Z`) and then title, case-insensitive. Same `pack` rules as
    /// [`Library::categories`]. `limit` 0 means [`BROWSE_DEFAULT_LIMIT`]; larger
    /// values are capped at [`BROWSE_MAX_LIMIT`]. An invalid `letter` is an error.
    pub fn list_articles(&self, q: &ArticleQuery) -> anyhow::Result<ArticlePage> {
        let limit = match q.limit {
            0 => BROWSE_DEFAULT_LIMIT,
            n => n.min(BROWSE_MAX_LIMIT),
        };
        let mut letter = q.letter.as_deref().map(normalize_letter).transpose()?;
        let prefix = q
            .title_prefix
            .as_deref()
            .map(str::trim_start)
            .filter(|p| !p.is_empty());
        if let Some(p) = prefix {
            // A title prefix fixes the letter, which keeps the query on an index.
            let pl = schema::title_letter(p);
            if letter.as_ref().is_some_and(|l| *l != pl) {
                return Ok(ArticlePage::default());
            }
            letter = Some(pl);
        }
        let docs = q.pack.as_deref() == Some(DOCUMENTS_PACK);
        let (db, browse) = if docs {
            (&self.documents, true)
        } else {
            match &self.bundled {
                Some(b) => (b, self.bundled_browse),
                None => return Ok(ArticlePage::default()),
            }
        };
        let conn = lock(db);
        let pack = if docs { None } else { q.pack.as_deref() };
        let category = q.category.as_deref();

        if !browse {
            let mut rows: Vec<ArticleInfo> = legacy_rows(&conn, pack, category)?
                .into_iter()
                .filter(|i| {
                    letter
                        .as_deref()
                        .is_none_or(|l| schema::title_letter(&i.title) == l)
                        && prefix
                            .is_none_or(|p| i.title.to_lowercase().starts_with(&p.to_lowercase()))
                })
                .collect();
            rows.sort_by_cached_key(|i| (schema::title_letter(&i.title), i.title.to_lowercase()));
            let total = rows.len() as u64;
            let articles = rows
                .into_iter()
                .skip(q.offset.min(usize::MAX as u64) as usize)
                .take(limit as usize)
                .collect();
            return Ok(ArticlePage { total, articles });
        }

        let (where_sql, args) = browse_where(pack, category, letter.as_deref(), prefix);
        let total: i64 = if prefix.is_none() && !docs {
            // Precomputed by the builder; no scan even for a 900k article pack.
            let mut stmt = conn.prepare_cached(
                "SELECT COALESCE(SUM(n), 0) FROM browse_counts
                 WHERE (?1 IS NULL OR pack = ?1) AND (?2 IS NULL OR category = ?2)
                   AND (?3 IS NULL OR letter = ?3)",
            )?;
            stmt.query_row(params![pack, category, letter], |r| r.get(0))?
        } else {
            let sql = format!("SELECT COUNT(*) FROM articles a {where_sql}");
            let mut stmt = conn.prepare_cached(&sql)?;
            stmt.query_row(rusqlite::params_from_iter(args.iter()), |r| r.get(0))?
        };
        let sql = browse_select_sql(&where_sql);
        let mut stmt = conn.prepare_cached(&sql)?;
        let mut all = args.clone();
        all.push(rusqlite::types::Value::Integer(limit as i64));
        all.push(rusqlite::types::Value::Integer(
            q.offset.min(i64::MAX as u64) as i64,
        ));
        let articles = stmt
            .query_map(rusqlite::params_from_iter(all.iter()), info_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ArticlePage {
            total: total.max(0) as u64,
            articles,
        })
    }

    fn browse_for(&self, id: &str) -> bool {
        id.starts_with(DOC_PREFIX) || self.bundled_browse
    }

    /// Does the database holding `id` have the schema v3 originals columns?
    fn originals_for(&self, id: &str) -> bool {
        id.starts_with(DOC_PREFIX) || self.bundled_originals
    }

    fn db_for(&self, id: &str) -> Option<&Mutex<Connection>> {
        if id.starts_with(DOC_PREFIX) {
            Some(&self.documents)
        } else {
            self.bundled.as_ref()
        }
    }
}

/// `articles.original` of one article as an [`Original`] (schema v3 databases only).
fn original_of(conn: &Connection, id: &str) -> Result<Option<Original>> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT pack, original FROM articles WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((Some(pack), Some(path))) if build::pack_file_ok(&path) => Some(Original {
            pack,
            kind: path.rsplit('.').next().unwrap_or("").to_ascii_lowercase(),
            path,
        }),
        _ => None,
    })
}

/// Remove every user document's index rows (the files are untouched).
fn clear_documents(conn: &Connection) -> Result<()> {
    let ids: Vec<String> = {
        let mut stmt = conn.prepare("SELECT id FROM articles")?;
        stmt.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    for id in ids {
        hybrid::delete_doc_vectors(conn, &id)?;
        schema::delete_article(conn, &id)?;
        conn.execute("DELETE FROM documents WHERE id = ?1", [&id])?;
    }
    Ok(())
}

fn lock(m: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    // A panic while holding the lock leaves SQLite itself consistent; keep going.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn lock_any<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn mtime_ns(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn article_info(conn: &Connection, id: &str, browse: bool) -> Result<Option<ArticleInfo>> {
    let sql = format!(
        "SELECT {INFO_COLUMNS} FROM articles a WHERE a.id = ?1",
        INFO_COLUMNS = info_columns(browse)
    );
    Ok(conn.query_row(&sql, [id], info_from_row).optional()?)
}

/// Columns read by [`info_from_row`], for a schema with or without `category`.
fn info_columns(browse: bool) -> &'static str {
    if browse {
        "a.id, a.title, a.pack, a.source_url, a.license, a.credit, a.origin,
         (SELECT COUNT(*) FROM passages p WHERE p.article_id = a.id), a.category"
    } else {
        "a.id, a.title, a.pack, a.source_url, a.license, a.credit, a.origin,
         (SELECT COUNT(*) FROM passages p WHERE p.article_id = a.id), 'Other'"
    }
}

/// `letter` as stored: `A` to `Z` (case-insensitive input) or `#`.
fn normalize_letter(l: &str) -> Result<String> {
    let t = l.trim();
    let mut chars = t.chars();
    match (chars.next(), chars.next()) {
        (Some('#'), None) => Ok("#".into()),
        (Some(c), None) if c.is_ascii_alphabetic() => Ok(c.to_ascii_uppercase().to_string()),
        _ => bail!("letter must be A to Z or #, got {l:?}"),
    }
}

/// WHERE clause and arguments for a browse query on a schema v2 database.
fn browse_where(
    pack: Option<&str>,
    category: Option<&str>,
    letter: Option<&str>,
    prefix: Option<&str>,
) -> (String, Vec<rusqlite::types::Value>) {
    use rusqlite::types::Value;
    let mut conds = Vec::new();
    let mut args = Vec::new();
    if let Some(p) = pack {
        conds.push("a.pack = ?");
        args.push(Value::Text(p.to_string()));
    }
    if let Some(c) = category {
        conds.push("a.category = ?");
        args.push(Value::Text(c.to_string()));
    }
    if let Some(l) = letter {
        conds.push("a.letter = ?");
        args.push(Value::Text(l.to_string()));
    }
    if let Some(p) = prefix {
        // A range on the NOCASE title index. U+10FFFF sorts after any continuation.
        conds.push("a.title >= ? COLLATE NOCASE AND a.title < ? COLLATE NOCASE");
        args.push(Value::Text(p.to_string()));
        args.push(Value::Text(format!("{p}\u{10FFFF}")));
    }
    let sql = if conds.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conds.join(" AND "))
    };
    (sql, args)
}

fn browse_select_sql(where_sql: &str) -> String {
    format!(
        "SELECT {} FROM articles a {where_sql}
         ORDER BY a.letter, a.title COLLATE NOCASE LIMIT ? OFFSET ?",
        info_columns(true)
    )
}

/// Every article in a schema v1 index matching `pack` (categories are all "Other").
fn legacy_rows(
    conn: &Connection,
    pack: Option<&str>,
    category: Option<&str>,
) -> Result<Vec<ArticleInfo>> {
    if category.is_some_and(|c| c != schema::CATEGORY_OTHER) {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT {} FROM articles a WHERE (?1 IS NULL OR a.pack = ?1)",
        info_columns(false)
    );
    let mut stmt = conn.prepare(&sql)?;
    Ok(stmt
        .query_map([pack], info_from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

fn info_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ArticleInfo> {
    Ok(ArticleInfo {
        id: r.get(0)?,
        title: r.get(1)?,
        pack: r.get(2)?,
        source_url: r.get(3)?,
        license: r.get(4)?,
        credit: r.get(5)?,
        origin: r.get(6)?,
        passage_count: r.get::<_, i64>(7)?.max(0) as u32,
        category: r.get(8)?,
    })
}

/// Which MATCH parts a large index searches (indexes into `counts`, in order): those
/// in at most [`COMMON_PART_SHARE`] of `total` passages. `None` when every part is
/// over it: ranking any of them would score hundreds of thousands of passages.
fn kept_parts(counts: &[u64], total: u64) -> Option<Vec<usize>> {
    let limit = (total as f64 * COMMON_PART_SHARE) as u64;
    let keep: Vec<usize> = (0..counts.len()).filter(|&i| counts[i] <= limit).collect();
    (!keep.is_empty()).then_some(keep)
}

/// How a database's BM25 candidates are picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Candidates {
    /// The best matches by BM25 (FTS5 scores every match to sort them).
    Best,
    /// The first matches in index order, then ranked: for a query of only very common
    /// words in a large index, where scoring every match took seconds ("the": 3.8 s
    /// with the Full Wikipedia pack). Packs are built in order, so the emergency packs
    /// come first.
    First,
}

/// One database's hit with its raw BM25 relevance (positive, higher is better) and
/// source weight, before scores are made comparable across databases.
struct RawHit {
    pid: i64,
    hit: SearchHit,
    relevance: f64,
    weight: f64,
    /// Share of the query's concepts in the passage and title (see [`query::Query::coverage`]).
    coverage: f64,
}

/// Which passages of a database a search reads, by passage id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rows {
    All,
    UpTo(i64),
    After(i64),
}

/// The last passage id of the non-reference packs, when the index has a reference
/// pack ([`hybrid::REFERENCE_PACKS`]) and every other pack's passages come first
/// (ids 1 to n, as `library-build` writes packs in order). `None` otherwise, and the
/// index is searched as one.
fn reference_boundary(conn: &Connection) -> Result<Option<i64>> {
    let packs: Vec<String> = conn
        .prepare("SELECT id FROM packs")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let (refs, others): (Vec<&String>, Vec<&String>) = packs
        .iter()
        .partition(|p| hybrid::REFERENCE_PACKS.contains(&p.as_str()));
    if refs.is_empty() || others.is_empty() {
        return Ok(None);
    }
    let marks = vec!["?"; others.len()].join(",");
    let (max, count): (Option<i64>, i64) = conn.query_row(
        &format!(
            "SELECT max(p.pid), count(*) FROM articles a JOIN passages p ON p.article_id = a.id
             WHERE a.pack IN ({marks})"
        ),
        rusqlite::params_from_iter(others.iter()),
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // Ids are unique, so `count == max` means ids 1..=max are all these packs.
    Ok(max.filter(|&m| m == count))
}

/// Top passages from one database. BM25 picks a candidate set (10x oversampled,
/// at least 100, so the source weight can reorder it), then passages are ordered by `-bm25 * weight`.
fn search_db(
    conn: &Connection,
    expr: &str,
    terms: &query::Query,
    limit: usize,
    text: HitText,
    pick: Candidates,
    rows: Rows,
) -> Result<Vec<RawHit>> {
    let text_col = match text {
        HitText::Snippet => "m.snip",
        HitText::Full => "p.text",
    };
    let order = match pick {
        Candidates::Best => "ORDER BY r ",
        Candidates::First => "",
    };
    // FTS5 uses a rowid range with MATCH, so only that range is scored.
    let range = match rows {
        Rows::All => String::new(),
        Rows::UpTo(n) => format!("AND rowid <= {n} "),
        Rows::After(n) => format!("AND rowid > {n} "),
    };
    let sql = format!(
        "SELECT p.article_id, p.idx, a.title, {text_col}, -m.r AS rel, a.weight, a.origin, a.pack,
                p.text, p.pid
         FROM (SELECT rowid AS pid, bm25(passages_fts, 2.0, 1.0) AS r,
                      snippet(passages_fts, 1, '', '', '…', 40) AS snip
               FROM passages_fts WHERE passages_fts MATCH ?1 {range}{order}LIMIT ?2) m
         JOIN passages p ON p.pid = m.pid
         JOIN articles a ON a.id = p.article_id
         ORDER BY rel * a.weight DESC LIMIT ?3"
    );
    // FTS5 scores every match anyway, so a wide candidate pool is cheap. It lets
    // the source weight lift official passages that BM25 ranks below the top few.
    let candidates = (limit.saturating_mul(10)).max(100) as i64;
    let mut stmt = conn.prepare_cached(&sql)?;
    let hits = stmt
        .query_map(
            params![expr, candidates, (limit.saturating_mul(4)) as i64],
            |r| {
                let relevance: f64 = r.get(4)?;
                let weight: f64 = r.get(5)?;
                let title: String = r.get(2)?;
                let full: String = r.get(8)?;
                let coverage = terms.coverage(&title, &full);
                Ok(RawHit {
                    pid: r.get(9)?,
                    hit: SearchHit {
                        article_id: r.get(0)?,
                        passage: r.get::<_, i64>(1)? as u32,
                        title: r.get(2)?,
                        text: r.get(3)?,
                        score: relevance * weight,
                        origin: r.get(6)?,
                        pack: r.get(7)?,
                    },
                    relevance,
                    weight,
                    coverage,
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(hits)
}

/// Share of the result list kept for user documents when they match (one in three).
pub const DOCUMENT_SHARE_DIVISOR: usize = 3;

/// Merge library and document hits into one list of `limit`.
///
/// Raw BM25 values are not comparable across the two databases: IDF depends on each
/// database's size, and FTS5 clamps it to 1e-6 when a term is in half the rows, so a
/// small documents index scores around 1e-6 against about 10 for the library. So
/// each hit's score is `weight * coverage * (0.5 + 0.5 * relevance / best)`, where
/// `coverage` is the share of query words the passage contains (comparable across
/// databases) and `relevance / best` is BM25 scaled so each database's best hit is
/// 1.0. Matching user documents also keep at least `limit / 3` places (rounded up)
/// when they have that many hits, so they never drop out behind a large library.
/// Library hits from a reference pack are scaled by `cfg.reference_pack_weight`.
fn merge_hits(
    library: Vec<RawHit>,
    documents: Vec<RawHit>,
    limit: usize,
    cfg: &HybridConfig,
) -> Vec<SearchHit> {
    let strip = |v: Vec<hybrid::Ranked>| v.into_iter().map(|r| r.hit).collect();
    let mut library = bm25_ranked(library);
    hybrid::weigh_packs(&mut library, cfg);
    merge_ranked(strip(library), strip(bm25_ranked(documents)), limit)
}

/// One database's BM25 hits with comparable scores (see [`merge_hits`]), best first.
fn bm25_ranked(hits: Vec<RawHit>) -> Vec<hybrid::Ranked> {
    let best = hits.iter().map(|h| h.relevance).fold(0.0_f64, f64::max);
    let mut out: Vec<hybrid::Ranked> = hits
        .into_iter()
        .map(|mut h| {
            let rel = if best > 0.0 { h.relevance / best } else { 1.0 };
            h.hit.score = h.weight * h.coverage.max(0.05) * (0.5 + 0.5 * rel);
            hybrid::Ranked {
                pid: h.pid,
                hit: h.hit,
            }
        })
        .collect();
    out.sort_by(|a, b| b.hit.score.total_cmp(&a.hit.score));
    out
}

/// Fuse one database's BM25 list with its vector candidates (see [`hybrid::fuse`]).
fn fuse_db(
    conn: &Connection,
    bm25: Vec<hybrid::Ranked>,
    vectors: &[(i64, f32)],
    text: HitText,
    cfg: &HybridConfig,
    vector_cap: usize,
) -> Result<Vec<SearchHit>> {
    let known: HashSet<i64> = bm25.iter().map(|r| r.pid).collect();
    let missing: Vec<i64> = vectors
        .iter()
        .map(|v| v.0)
        .filter(|p| !known.contains(p))
        .collect();
    let lookup = hybrid::load_hits(conn, &missing, text)?;
    Ok(hybrid::fuse(bm25, vectors, lookup, cfg, vector_cap)
        .into_iter()
        .map(|r| r.hit)
        .collect())
}

/// Merge two databases' ranked hits (comparable scores, best first) into one list of
/// `limit`: at most [`MAX_PASSAGES_PER_ARTICLE`] per article, and matching user
/// documents keep at least `limit / 3` places (rounded up) when they have that many.
fn merge_ranked(lib: Vec<SearchHit>, docs: Vec<SearchHit>, limit: usize) -> Vec<SearchHit> {
    let by_score = |a: &SearchHit, b: &SearchHit| b.score.total_cmp(&a.score);
    let lib = diversify(lib, limit);
    let mut docs = diversify(docs, limit);
    let share = limit.div_ceil(DOCUMENT_SHARE_DIVISOR).min(docs.len());
    let mut out: Vec<SearchHit> = docs.drain(..share).collect();
    let mut rest: Vec<SearchHit> = lib.into_iter().chain(docs).collect();
    rest.sort_by(by_score);
    out.extend(rest.into_iter().take(limit.saturating_sub(out.len())));
    out.sort_by(by_score);
    out
}

/// Most passages one article may hold in a result list while other articles match.
pub const MAX_PASSAGES_PER_ARTICLE: usize = 2;

/// Keep at most [`MAX_PASSAGES_PER_ARTICLE`] passages per article, in score order;
/// extra passages fill the list only when too few other articles matched.
fn diversify(sorted: Vec<SearchHit>, limit: usize) -> Vec<SearchHit> {
    let mut per: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let (mut keep, mut extra) = (Vec::new(), Vec::new());
    for h in sorted {
        let n = per.entry(h.article_id.clone()).or_insert(0);
        *n += 1;
        if *n <= MAX_PASSAGES_PER_ARTICLE {
            keep.push(h);
        } else {
            extra.push(h);
        }
    }
    let missing = limit.saturating_sub(keep.len());
    keep.extend(extra.into_iter().take(missing));
    keep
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
    fn large_index_leaves_out_common_parts() {
        // 11.6 million passages: the limit is 116,434.
        let total = 11_643_405;
        // "tap", "water", "bleach", "use"
        assert_eq!(
            kept_parts(&[17_954, 420_501, 5_067, 2_326_274], total),
            Some(vec![0, 2])
        );
        // One rare part is enough; the common ones are not ranked.
        assert_eq!(kept_parts(&[17_954, 420_501], total), Some(vec![0]));
        // Everything common ("the", "is it"): first matches, not the best.
        assert_eq!(kept_parts(&[2_326_274, 420_501, 840_463], total), None);
        assert_eq!(kept_parts(&[], total), None);
        assert_eq!(kept_parts(&[5, 6], total), Some(vec![0, 1]));
    }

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

    fn browse_fixture() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let mk = |pack: &str, files: &[(&str, &str, Option<&str>)]| {
            let p = dir.path().join(pack);
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(
                p.join("pack.toml"),
                format!("id = \"{pack}\"\nname = \"{pack}\"\ndate = \"2026-11-05\"\n"),
            )
            .unwrap();
            for (id, title, cat) in files {
                let cat = cat.map(|c| format!("category: {c}\n")).unwrap_or_default();
                std::fs::write(
                    p.join(format!("{id}.md")),
                    format!(
                        "---\nid: {id}\ntitle: {title}\nsource_url: https://www.ready.gov/{id}\nlicense: public-domain\n{cat}---\n# {title}\n\nSome text about {title}.\n"
                    ),
                )
                .unwrap();
            }
            p
        };
        let a = mk(
            "alpha",
            &[
                ("a-water", "water storage", Some("Water")),
                ("a-boil", "Boil water", Some("Water")),
                ("a-bleach", "Bleach", Some("Water")),
                ("a-food", "Food safety", Some("Food")),
                ("a-3m", "3M masks", None),
                ("a-emile", "Émile", None),
            ],
        );
        let b = mk("beta", &[("b-wells", "Wells", Some("Water"))]);
        let out = dir.path().join("out");
        build::build_library(&[a, b], &out).unwrap();
        let lib = Library::open(
            &out.join("index/library.sqlite"),
            &dir.path().join("docs/documents.sqlite"),
        )
        .unwrap();
        (dir, lib)
    }

    fn q(pack: Option<&str>) -> ArticleQuery {
        ArticleQuery {
            pack: pack.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn browse_categories_and_letters() {
        let (_d, lib) = browse_fixture();
        let cats = lib.categories(Some("alpha")).unwrap();
        let names: Vec<(&str, u64)> = cats
            .iter()
            .map(|c| (c.name.as_str(), c.article_count))
            .collect();
        assert_eq!(names, vec![("Food", 1), ("Water", 3), ("Other", 2)]);
        assert_eq!(lib.categories(None).unwrap().len(), 4);
        assert!(lib.categories(Some("nope")).unwrap().is_empty());

        let letters = lib.letter_counts(Some("alpha"), None).unwrap();
        assert_eq!(letters.get("B"), Some(&2));
        assert_eq!(letters.get("E"), Some(&1));
        assert_eq!(letters.get("#"), Some(&1));
        assert_eq!(letters.get("Z"), None);
        let water = lib.letter_counts(None, Some("Water")).unwrap();
        assert_eq!(water.values().sum::<u64>(), 4);

        let info = lib.article_info("a-boil").unwrap().unwrap();
        assert_eq!(info.category.as_deref(), Some("Water"));
        assert_eq!(
            lib.article_info("a-3m")
                .unwrap()
                .unwrap()
                .category
                .as_deref(),
            Some("Other")
        );
    }

    #[test]
    fn browse_lists_pages_in_title_order() {
        let (_d, lib) = browse_fixture();
        let page = lib.list_articles(&q(Some("alpha"))).unwrap();
        assert_eq!(page.total, 6);
        let titles: Vec<&str> = page.articles.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "3M masks",
                "Bleach",
                "Boil water",
                "Émile",
                "Food safety",
                "water storage"
            ]
        );
        assert_eq!(page.articles[1].passage_count, 1);

        let mut p2 = q(Some("alpha"));
        p2.offset = 4;
        p2.limit = 1;
        let page = lib.list_articles(&p2).unwrap();
        assert_eq!(page.total, 6);
        assert_eq!(page.articles.len(), 1);
        assert_eq!(page.articles[0].title, "Food safety");

        let mut w = q(None);
        w.category = Some("Water".into());
        let page = lib.list_articles(&w).unwrap();
        assert_eq!(page.total, 4);

        let mut b = q(Some("alpha"));
        b.letter = Some("b".into());
        let page = lib.list_articles(&b).unwrap();
        assert_eq!(page.total, 2);

        let mut pre = q(Some("alpha"));
        pre.title_prefix = Some("BO".into());
        let page = lib.list_articles(&pre).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.articles[0].id, "a-boil");
        pre.letter = Some("W".into());
        assert_eq!(lib.list_articles(&pre).unwrap().total, 0);

        let mut bad = q(None);
        bad.letter = Some("AB".into());
        assert!(lib.list_articles(&bad).is_err());

        let mut big = q(None);
        big.limit = 100_000;
        assert_eq!(lib.list_articles(&big).unwrap().articles.len(), 7);
    }

    #[test]
    fn browse_lists_documents() {
        let (d, lib) = browse_fixture();
        let docs = d.path().join("docs/files");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(docs.join("zebra notes.txt"), "Stripes and more stripes.").unwrap();
        std::fs::write(docs.join("apple plan.md"), "# Plan\n\nApples.").unwrap();
        lib.sync_documents(&docs).unwrap();
        let page = lib.list_articles(&q(Some(DOCUMENTS_PACK))).unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.articles[0].title, "apple plan");
        assert_eq!(page.articles[0].category.as_deref(), Some("Other"));
        let cats = lib.categories(Some(DOCUMENTS_PACK)).unwrap();
        assert_eq!(cats.len(), 1);
        assert_eq!(cats[0].article_count, 2);
        let letters = lib.letter_counts(Some(DOCUMENTS_PACK), None).unwrap();
        assert_eq!(letters.get("Z"), Some(&1));
        // Library browse does not mix in documents.
        assert_eq!(lib.list_articles(&q(None)).unwrap().total, 7);
    }

    /// A library with `n` articles that all mention water, and an empty documents index.
    fn big_water_library(n: usize) -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("water");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(
            p.join("pack.toml"),
            "id = \"water\"\nname = \"Water\"\ndate = \"2026-11-05\"\n",
        )
        .unwrap();
        for i in 0..n {
            std::fs::write(
                p.join(format!("w{i}.md")),
                format!(
                    "---\nid: w{i}\ntitle: Water note {i}\nsource_url: https://www.ready.gov/w{i}\nlicense: public-domain\n---\nStore water. Treat water with bleach. Water storage tip number {i}.\n"
                ),
            )
            .unwrap();
        }
        let out = dir.path().join("out");
        build::build_library(&[p], &out).unwrap();
        let lib = Library::open(
            &out.join("index/library.sqlite"),
            &dir.path().join("docs/documents.sqlite"),
        )
        .unwrap();
        (dir, lib)
    }

    #[test]
    fn strong_document_matches_rank_near_the_top() {
        let (d, lib) = big_water_library(80);
        let docs = d.path().join("docs/files");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(
            docs.join("our well.txt"),
            "Our well water: treat well water with bleach before storage. Well water test results.",
        )
        .unwrap();
        lib.sync_documents(&docs).unwrap();
        let hits = lib.search("well water bleach storage", 10).unwrap();
        assert_eq!(hits.len(), 10);
        let pos = hits
            .iter()
            .position(|h| h.origin == "documents")
            .expect("document missing from results");
        assert!(pos <= 2, "document ranked {pos}: {hits:?}");
        // Library results still fill the rest.
        assert!(hits.iter().filter(|h| h.origin == "library").count() >= 6);
    }

    #[test]
    fn sync_skips_appledouble_and_ds_store() {
        let dir = tempfile::tempdir().unwrap();
        let files = dir.path().join("files");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("notes.txt"), "Real notes about water.").unwrap();
        // exFAT sidecars macOS writes next to real files.
        std::fs::write(files.join("._notes.txt"), b"\x00\x05\x16\x07Mac OS X").unwrap();
        std::fs::write(files.join("._report.pdf"), b"\x00\x05\x16\x07").unwrap();
        std::fs::write(files.join(".DS_Store"), b"\x00\x00\x00\x01Bud1").unwrap();
        let lib = Library::open(
            &dir.path().join("none.sqlite"),
            &dir.path().join("documents.sqlite"),
        )
        .unwrap();
        let report = lib.sync_documents_report(&files).unwrap();
        assert_eq!(report.added, vec!["notes.txt".to_string()]);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let names: Vec<String> = lib
            .list_documents()
            .unwrap()
            .into_iter()
            .map(|d| d.file_name)
            .collect();
        assert_eq!(names, vec!["notes.txt".to_string()]);
    }

    #[test]
    fn documents_keep_a_fair_share() {
        let (d, lib) = big_water_library(60);
        let docs = d.path().join("docs/files");
        std::fs::create_dir_all(&docs).unwrap();
        for i in 0..6 {
            std::fs::write(
                docs.join(format!("note {i}.txt")),
                format!("A short note {i} that says water once."),
            )
            .unwrap();
        }
        lib.sync_documents(&docs).unwrap();
        let hits = lib.search("water", 9).unwrap();
        assert_eq!(hits.len(), 9);
        let n_docs = hits.iter().filter(|h| h.origin == "documents").count();
        assert!(n_docs >= 3, "only {n_docs} documents in {hits:?}");
        assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
        // With no document match, the library fills the whole list.
        assert_eq!(
            lib.search("bleach", 9)
                .unwrap()
                .iter()
                .filter(|h| h.origin == "library")
                .count(),
            9
        );
    }

    #[test]
    fn one_article_does_not_fill_the_list() {
        let (_d, lib) = big_water_library(10);
        let hits = lib.search("water", 6).unwrap();
        assert_eq!(hits.len(), 6);
        let mut ids: Vec<&str> = hits.iter().map(|h| h.article_id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 6);
        // Passages of a single matching article still fill the list when alone.
        let h = diversify(
            (0..5)
                .map(|i| SearchHit {
                    article_id: "a".into(),
                    passage: i,
                    title: "A".into(),
                    text: String::new(),
                    score: 1.0,
                    origin: "library".into(),
                    pack: None,
                })
                .collect(),
            4,
        );
        assert_eq!(h.len(), 4);
    }

    #[test]
    fn ligatures_and_wide_forms_match_plain_queries() {
        let (d, lib) = browse_fixture();
        let docs = d.path().join("docs/files");
        std::fs::create_dir_all(&docs).unwrap();
        // U+FB01 LATIN SMALL LIGATURE FI, as PDF text extraction often produces.
        std::fs::write(
            docs.join("birds.txt"),
            "The zebra\u{FB01}nch eats seeds. ＷＡＴＥＲ.",
        )
        .unwrap();
        lib.sync_documents(&docs).unwrap();
        let hits = lib.search("zebrafinch", 5).unwrap();
        assert!(hits.iter().any(|h| h.origin == "documents"), "{hits:?}");
        // A query typed with the ligature also matches.
        assert!(!lib.search("zebra\u{FB01}nch", 5).unwrap().is_empty());
        let art = lib
            .read_article(&document_id("birds.txt"))
            .unwrap()
            .unwrap();
        assert!(art.passages[0].text.contains("zebrafinch"));
        assert!(art.passages[0].text.contains("WATER"));
    }

    #[test]
    fn documents_indexed_before_nfkc_are_reindexed() {
        let dir = tempfile::tempdir().unwrap();
        let docs_db = dir.path().join("documents.sqlite");
        let files = dir.path().join("files");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("a.txt"), "zebra\u{FB01}nch").unwrap();
        {
            let lib = Library::open(&dir.path().join("none.sqlite"), &docs_db).unwrap();
            lib.sync_documents(&files).unwrap();
            assert_eq!(lib.list_documents().unwrap().len(), 1);
            // Pretend this index was written by an older build.
            let c = lock(&lib.documents);
            c.execute("DELETE FROM meta WHERE key = 'text_normalization'", [])
                .unwrap();
        }
        let lib = Library::open(&dir.path().join("none.sqlite"), &docs_db).unwrap();
        assert!(lib.list_documents().unwrap().is_empty(), "rows not cleared");
        let report = lib.sync_documents_report(&files).unwrap();
        assert_eq!(report.added, vec!["a.txt".to_string()]);
        assert!(!lib.search("zebrafinch", 3).unwrap().is_empty());
    }

    #[test]
    fn browse_reads_a_v1_bundled_index() {
        let (d, lib) = browse_fixture();
        drop(lib);
        let idx = d.path().join("out/index/library.sqlite");
        {
            let c = Connection::open(&idx).unwrap();
            c.execute_batch(
                "DROP INDEX articles_browse_cat; DROP INDEX articles_browse_letter;
                 DROP INDEX articles_browse_title; DROP TABLE browse_counts;
                 ALTER TABLE articles DROP COLUMN category;
                 ALTER TABLE articles DROP COLUMN letter;
                 UPDATE meta SET value = '1' WHERE key = 'schema_version';",
            )
            .unwrap();
        }
        let lib = Library::open(&idx, &d.path().join("docs/documents.sqlite")).unwrap();
        assert!(!lib.bundled_browse);
        let cats = lib.categories(Some("alpha")).unwrap();
        assert_eq!(cats.len(), 1);
        assert_eq!((cats[0].name.as_str(), cats[0].article_count), ("Other", 6));
        let mut b = q(Some("alpha"));
        b.letter = Some("B".into());
        let page = lib.list_articles(&b).unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.articles[0].title, "Bleach");
        assert_eq!(
            lib.letter_counts(Some("alpha"), None).unwrap().get("#"),
            Some(&1)
        );
        assert_eq!(
            lib.article_info("a-boil")
                .unwrap()
                .unwrap()
                .category
                .as_deref(),
            Some("Other")
        );
        assert!(!lib.search("bleach", 3).unwrap().is_empty());
    }

    #[test]
    fn browse_queries_use_indexes() {
        let (_d, lib) = browse_fixture();
        let conn = lock(lib.bundled.as_ref().unwrap());
        let cases = [
            (Some("alpha"), None, None, None),
            (Some("alpha"), Some("Water"), None, None),
            (Some("alpha"), Some("Water"), Some("B"), None),
            (Some("alpha"), None, Some("B"), None),
            (Some("alpha"), None, Some("B"), Some("Bo")),
            (Some("alpha"), Some("Water"), Some("B"), Some("Bo")),
        ];
        for (pack, cat, letter, prefix) in cases {
            let (w, args) = browse_where(pack, cat, letter, prefix);
            let sql = format!("EXPLAIN QUERY PLAN {}", browse_select_sql(&w));
            let mut all = args.clone();
            all.push(rusqlite::types::Value::Integer(10));
            all.push(rusqlite::types::Value::Integer(0));
            let mut stmt = conn.prepare(&sql).unwrap();
            let plan: Vec<String> = stmt
                .query_map(rusqlite::params_from_iter(all.iter()), |r| r.get(3))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            let plan = plan.join("; ");
            assert!(
                !plan.contains("TEMP B-TREE") && !plan.contains("SCAN a"),
                "{pack:?} {cat:?} {letter:?} {prefix:?}: {plan}"
            );
        }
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
