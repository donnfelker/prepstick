//! The bundled library's index files.
//!
//! A stick holds one index file per pack, `library/index/<pack>.sqlite`, each a
//! complete index of the current schema for that pack alone (its `packs` table has
//! one row), with the pack's passage vectors beside it in `<pack>.vectors.bin`
//! (`docs/decisions/2026-11-15-library-index-per-pack.md`). Each file has its own
//! connection; search runs on every file and merges the hits
//! (`docs/decisions/2026-11-15-library-index-connections.md`). Passage ids start at 1
//! in every file, so a passage is known by its file and its id ([`PassageKey`]).
//!
//! Older sticks and images have one `library/index/library.sqlite` for every pack and
//! one `vectors.bin`. That layout is still read, read-only, when the folder has no
//! per-pack file; when both are there, the per-pack files are used.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{COMMON_PART_SHARE, COMMON_PRUNE_MIN_PASSAGES, Candidates, hybrid, lock_any};

/// The single index file of the older layout.
pub const LEGACY_INDEX: &str = "library.sqlite";
/// The vector file of the older layout.
pub const LEGACY_VECTORS: &str = crate::vectors::FILE_NAME;
/// Extension of a per-pack index file (`<pack>.sqlite`).
pub const INDEX_EXT: &str = "sqlite";
/// Suffix of a per-pack vector file (`<pack>.vectors.bin`).
pub const VECTORS_SUFFIX: &str = ".vectors.bin";

/// A passage of the bundled library: (index file, passage id). Ids repeat across files.
pub(crate) type PassageKey = (usize, i64);

/// `<dir>/<pack>.sqlite`.
pub fn pack_index_file(dir: &Path, pack: &str) -> PathBuf {
    dir.join(format!("{pack}.{INDEX_EXT}"))
}

/// The vector file that belongs to an index file: `vectors.bin` beside
/// `library.sqlite`, `<pack>.vectors.bin` beside `<pack>.sqlite`.
pub fn vectors_file_for(index: &Path) -> PathBuf {
    let dir = index.parent().unwrap_or(Path::new(""));
    if index.file_name().is_some_and(|n| n == LEGACY_INDEX) {
        return dir.join(LEGACY_VECTORS);
    }
    let stem = index
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    dir.join(format!("{stem}{VECTORS_SUFFIX}"))
}

/// Is `name` a per-pack index file name (`<pack>.sqlite`, not `library.sqlite`)?
fn is_pack_index_name(name: &str) -> bool {
    !name.starts_with('.')
        && name != LEGACY_INDEX
        && name
            .strip_suffix(INDEX_EXT)
            .and_then(|s| s.strip_suffix('.'))
            .is_some_and(|s| !s.is_empty())
}

/// The per-pack index files in `dir`, sorted by name.
pub fn pack_index_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    for e in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if is_pack_index_name(&name) && e.path().is_file() {
            out.push(e.path());
        }
    }
    out.sort();
    Ok(out)
}

/// The index files to open for `path`: a file is opened alone; a folder gives its
/// per-pack files, or its `library.sqlite` when it has none; a missing path gives
/// none (zero packs).
pub fn index_files(path: &Path) -> Result<Vec<PathBuf>> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    if !path.is_dir() {
        return Ok(Vec::new());
    }
    let per_pack = pack_index_files(path)?;
    if !per_pack.is_empty() {
        return Ok(per_pack);
    }
    let legacy = path.join(LEGACY_INDEX);
    Ok(if legacy.is_file() {
        vec![legacy]
    } else {
        Vec::new()
    })
}

/// A cached passage count of one MATCH part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartCount {
    Exact(u64),
    /// Counting stopped here: the part is in at least this many passages.
    AtLeast(u64),
}

/// Cached part counts before the cache is cleared.
const PART_COUNT_CACHE_MAX: usize = 100_000;

/// One open bundled index file.
pub(crate) struct Bundled {
    pub path: PathBuf,
    pub conn: Mutex<Connection>,
    /// Pack ids in this file (one for a per-pack file).
    pub packs: Vec<String>,
    /// The file has the schema v2 browse columns and `browse_counts`.
    pub browse: bool,
    /// The file has the schema v3 originals, pages, and pictures.
    pub originals: bool,
    /// `meta.built_at` and passage count (its vector file must match).
    pub identity: (Option<String>, u64),
    /// In an older single file with a reference pack ([`hybrid::REFERENCE_PACKS`])
    /// whose passages all come after the other packs': the last passage id of the
    /// other packs. Keyword search then ranks the two groups apart.
    pub reference_from: Option<i64>,
    /// Every pack in this file is a reference pack.
    pub reference: bool,
    /// Passage counts of MATCH parts in this file, which never changes while the app
    /// runs (see [`Bundled::part_count_upto`]).
    part_counts: Mutex<HashMap<String, PartCount>>,
}

impl Bundled {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = crate::open_read_only(path)?;
        let what = format!("the library index {}", path.display());
        crate::schema::check_version(&conn, &what)?;
        let browse = crate::schema::has_browse_columns(&conn)?;
        let originals = crate::schema::has_original_columns(&conn)?;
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
        let packs: Vec<String> = conn
            .prepare("SELECT id FROM packs ORDER BY id")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let reference = !packs.is_empty()
            && packs
                .iter()
                .all(|p| hybrid::REFERENCE_PACKS.contains(&p.as_str()));
        let reference_from = reference_boundary(&conn, &packs).unwrap_or_else(|e| {
            tracing::warn!(
                "reading the pack ranges of {} failed: {e:#}",
                path.display()
            );
            None
        });
        Ok(Self {
            path: path.to_path_buf(),
            conn: Mutex::new(conn),
            packs,
            browse,
            originals,
            identity: (built_at, passages.max(0) as u64),
            reference_from,
            reference,
            part_counts: Mutex::new(HashMap::new()),
        })
    }

    pub fn passages(&self) -> u64 {
        self.identity.1
    }

    pub fn has_pack(&self, pack: &str) -> bool {
        self.packs.iter().any(|p| p == pack)
    }

    /// Does this file hold the article `id`?
    pub fn has_article(&self, id: &str) -> bool {
        let conn = crate::lock(&self.conn);
        conn.prepare_cached("SELECT 1 FROM articles WHERE id = ?1")
            .and_then(|mut s| s.exists([id]))
            .unwrap_or(false)
    }

    /// Passages of this file matching one MATCH part, cached.
    pub fn part_count(&self, conn: &Connection, part: &str) -> u64 {
        match self.part_count_upto(conn, part, None) {
            PartCount::Exact(n) | PartCount::AtLeast(n) => n,
        }
    }

    /// [`Bundled::part_count`] that may stop counting after `cap` passages (a part
    /// over the pruning limit needs no exact count).
    pub fn part_count_upto(&self, conn: &Connection, part: &str, cap: Option<u64>) -> PartCount {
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

    /// The MATCH expression for this file: every part, or in a large file
    /// ([`COMMON_PRUNE_MIN_PASSAGES`], by this file's own passage count) the parts
    /// that are not very common. Scoring BM25 over every passage with a word like
    /// "use" (2.3 million in the Full Wikipedia index) took seconds; counting a
    /// word's passages takes milliseconds. When every part is common ("the", "is
    /// it"), the second value is [`Candidates::First`]: the candidates are the first
    /// matches, not the best.
    pub fn expression(&self, conn: &Connection, parts: &[String]) -> (String, Candidates) {
        let total = self.passages();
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
                None => match self.part_count_upto(conn, p, Some(cap)) {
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
}

/// Which MATCH parts a large index searches (indexes into `counts`, in order): those
/// in at most [`COMMON_PART_SHARE`] of `total` passages. `None` when every part is
/// over it: ranking any of them would score hundreds of thousands of passages.
pub(crate) fn kept_parts(counts: &[u64], total: u64) -> Option<Vec<usize>> {
    let limit = (total as f64 * COMMON_PART_SHARE) as u64;
    let keep: Vec<usize> = (0..counts.len()).filter(|&i| counts[i] <= limit).collect();
    (!keep.is_empty()).then_some(keep)
}

/// The last passage id of the non-reference packs, when an older single index holds
/// a reference pack ([`hybrid::REFERENCE_PACKS`]) and every other pack's passages
/// come first (ids 1 to n, as `library-build` wrote packs in order). `None`
/// otherwise (always for a per-pack file), and the file is searched as one.
fn reference_boundary(conn: &Connection, packs: &[String]) -> Result<Option<i64>> {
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
    fn file_names() {
        assert!(is_pack_index_name("essentials.sqlite"));
        assert!(is_pack_index_name("wikipedia-full.sqlite"));
        assert!(!is_pack_index_name("library.sqlite"));
        assert!(!is_pack_index_name("._essentials.sqlite"));
        assert!(!is_pack_index_name(".sqlite"));
        assert!(!is_pack_index_name("essentials.sqlite.tmp"));
        assert!(!is_pack_index_name("essentials.vectors.bin"));
        let d = Path::new("/s/library/index");
        assert_eq!(
            vectors_file_for(&d.join("library.sqlite")),
            d.join("vectors.bin")
        );
        assert_eq!(
            vectors_file_for(&d.join("essentials.sqlite")),
            d.join("essentials.vectors.bin")
        );
        assert_eq!(
            pack_index_file(d, "medlineplus"),
            d.join("medlineplus.sqlite")
        );
    }
}
