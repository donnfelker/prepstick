//! Split an older single library index (`library.sqlite` and its `vectors.bin`)
//! into one index file and one vector file per pack ([`crate::bundled`]), without
//! reading the pack sources again.
//!
//! Each pack's rows are copied into a fresh file of the current schema: its `packs`
//! row, its articles, its passages under new ids 1 to n in the old id order, their
//! pictures, and `browse_counts`. The FTS5 index is then rebuilt from the copied rows,
//! so the file is the same as `library-build build` of that pack alone (same rows,
//! same BM25 statistics). Its vectors are the old file's records under the new ids;
//! the vector file carries the new file's `built_at` and passage count.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension};

use crate::bundled::{pack_index_file, vectors_file_for};
use crate::schema;
use crate::vectors::{self, VectorIndex, VectorMeta};

/// One pack written by [`split_index`].
#[derive(Debug, Clone, PartialEq)]
pub struct SplitPack {
    pub pack: String,
    pub index: PathBuf,
    pub articles: u64,
    pub passages: u64,
    /// The vector file and its record count, when vectors were given.
    pub vectors: Option<(PathBuf, u64)>,
}

/// Write `<out>/<pack>.sqlite` (and `<out>/<pack>.vectors.bin` when `old_vectors`
/// is given) for every pack of `old_index`, or only the packs in `only`. The old
/// index must use the current schema, and `old_vectors` must belong to it.
pub fn split_index(
    old_index: &Path,
    old_vectors: Option<&Path>,
    out: &Path,
    only: &[String],
) -> Result<Vec<SplitPack>> {
    let old = crate::open_read_only(old_index)?;
    let version: Option<String> = old
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if version.as_deref() != Some(schema::SCHEMA_VERSION) {
        bail!(
            "{} uses schema version {version:?}; only version {} can be split (rebuild it with library-build build)",
            old_index.display(),
            schema::SCHEMA_VERSION
        );
    }
    let normalization = schema::text_normalization(&old);
    if normalization.as_deref() != Some(schema::TEXT_NORMALIZATION) {
        bail!(
            "{} was indexed without {} text normalization; rebuild it with library-build build",
            old_index.display(),
            schema::TEXT_NORMALIZATION
        );
    }
    let old_built: Option<String> = old
        .query_row("SELECT value FROM meta WHERE key = 'built_at'", [], |r| {
            r.get(0)
        })
        .optional()?;
    let old_count: i64 = old.query_row("SELECT COUNT(*) FROM passages", [], |r| r.get(0))?;
    let vecs = match old_vectors {
        Some(p) => {
            let v = VectorIndex::open(p)?;
            let m = v.meta();
            if m.index_built_at != old_built || m.index_passages != Some(old_count.max(0) as u64) {
                bail!(
                    "{} was built for another index (built {:?} with {:?} passages; {} {:?} with {old_count})",
                    p.display(),
                    m.index_built_at,
                    m.index_passages,
                    old_index.display(),
                    old_built
                );
            }
            Some(v)
        }
        None => None,
    };
    let packs: Vec<String> = old
        .prepare("SELECT id FROM packs ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for p in only {
        if !packs.contains(p) {
            bail!(
                "{} has no pack {p} (it has {})",
                old_index.display(),
                packs.join(", ")
            );
        }
    }
    drop(old);
    std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    let mut done = Vec::new();
    for pack in packs.iter().filter(|p| only.is_empty() || only.contains(p)) {
        done.push(split_pack(old_index, vecs.as_ref(), out, pack)?);
    }
    Ok(done)
}

fn split_pack(
    old_index: &Path,
    vecs: Option<&VectorIndex>,
    out: &Path,
    pack: &str,
) -> Result<SplitPack> {
    let index = pack_index_file(out, pack);
    let tmp = index.with_extension("sqlite.tmp");
    let _ = std::fs::remove_file(&tmp);
    let conn = Connection::open(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
    conn.pragma_update(None, "journal_mode", "OFF")?;
    conn.pragma_update(None, "synchronous", "OFF")?;
    conn.pragma_update(None, "cache_size", -1_000_000)?;
    schema::create_library(&conn)?;
    conn.execute(
        "ATTACH DATABASE ?1 AS old",
        [crate::immutable_uri(old_index)],
    )?;
    conn.execute_batch("BEGIN")?;
    conn.execute(
        "INSERT INTO packs (id, name, date, article_count)
         SELECT id, name, date, article_count FROM old.packs WHERE id = ?1",
        [pack],
    )?;
    conn.execute_batch("CREATE TEMP TABLE map (new INTEGER PRIMARY KEY, old INTEGER NOT NULL)")?;
    let passages = conn.execute(
        "INSERT INTO temp.map (old)
         SELECT p.pid FROM old.passages p JOIN old.articles a ON a.id = p.article_id
         WHERE a.pack = ?1 ORDER BY p.pid",
        [pack],
    )? as u64;
    let articles = conn.execute(
        "INSERT INTO articles
             (id, pack, title, source_url, license, credit, origin, weight, category, letter, original)
         SELECT id, pack, title, source_url, license, credit, origin, weight, category, letter, original
         FROM old.articles WHERE pack = ?1 ORDER BY rowid",
        [pack],
    )? as u64;
    conn.execute(
        "INSERT INTO passages (pid, article_id, idx, text, page)
         SELECT m.new, p.article_id, p.idx, p.text, p.page
         FROM temp.map m JOIN old.passages p ON p.pid = m.old ORDER BY m.new",
        [],
    )?;
    conn.execute(
        "INSERT INTO passage_images (pid, ord, path, alt, at)
         SELECT m.new, i.ord, i.path, i.alt, i.at
         FROM temp.map m JOIN old.passage_images i ON i.pid = m.old ORDER BY m.new, i.ord",
        [],
    )?;
    schema::fill_browse_counts(&conn)?;
    let built_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('passage_count', ?1)",
        [passages.to_string()],
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('built_at', ?1)",
        [&built_at],
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value)
         SELECT 'split_from', value FROM old.meta WHERE key = 'built_at'",
        [],
    )?;
    conn.execute_batch("COMMIT")?;

    let vectors = match vecs {
        Some(v) => Some(split_vectors(&conn, v, &index, &built_at, passages)?),
        None => None,
    };

    conn.execute_batch(
        "INSERT INTO passages_fts(passages_fts) VALUES ('rebuild');
         INSERT INTO passages_fts(passages_fts) VALUES ('optimize');
         DROP TABLE temp.map;
         DETACH DATABASE old;
         VACUUM;",
    )?;
    conn.pragma_update(None, "journal_mode", "DELETE")?;
    drop(conn);
    if index.exists() {
        std::fs::remove_file(&index)?;
    }
    std::fs::rename(&tmp, &index)?;
    let vectors = match vectors {
        Some((partial, meta)) => {
            let path = vectors_file_for(&index);
            let fin = vectors::finish(&partial, &path, meta)?;
            std::fs::remove_file(&partial)?;
            Some((path, fin.count))
        }
        None => None,
    };
    Ok(SplitPack {
        pack: pack.to_string(),
        index,
        articles,
        passages,
        vectors,
    })
}

/// Copy the pack's vectors under their new ids into a `.partial` file beside the
/// new index. Returns it and the final file's header.
fn split_vectors(
    conn: &Connection,
    old: &VectorIndex,
    index: &Path,
    built_at: &str,
    passages: u64,
) -> Result<(PathBuf, VectorMeta)> {
    let m = old.meta();
    let meta = VectorMeta {
        format: vectors::FORMAT,
        model: m.model.clone(),
        quant: m.quant,
        count: 0,
        index_built_at: Some(built_at.to_string()),
        index_passages: Some(passages),
        created_at: chrono::Utc::now().to_rfc3339(),
        build_seconds: None,
    };
    let partial = vectors_file_for(index).with_extension("bin.partial");
    let _ = std::fs::remove_file(&partial);
    let (mut w, _) = vectors::open_partial(&partial, &meta)?;
    let mut stmt = conn.prepare("SELECT new, old FROM temp.map ORDER BY new")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let new = u32::try_from(r.get::<_, i64>(0)?)?;
        let old_pid = u32::try_from(r.get::<_, i64>(1)?)?;
        if let Some(raw) = old.raw_record(old_pid) {
            w.push_raw(new, raw)?;
        }
    }
    w.flush()?;
    Ok((partial, meta))
}
