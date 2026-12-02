//! Hybrid search: BM25 (FTS5) plus vector similarity, fused by reciprocal rank.
//!
//! For each database the keyword list (BM25, as before) and the vector list (cosine
//! similarity of the query's embedding to each passage's) are combined with
//! reciprocal rank fusion: a passage scores `1 / (k + rank_bm25) + w / (k + rank_vec)`,
//! leaving out a term when the passage is not in that list. Every hit is still a
//! passage with its `pid`, article id, and passage index, so citations,
//! `show_article`, and jump-to-passage work the same.
//!
//! Vectors for the bundled library come from one file per pack,
//! `library/index/<pack>.vectors.bin` (`vectors.bin` on older sticks; see
//! [`crate::vectors`] and [`crate::bundled`]). The bundled files' lists are fused as
//! one: BM25 hits and vector candidates of every pack, keyed by (file, passage id). User documents keep theirs in `passage_vectors` in
//! `data/documents.sqlite` (f32, keyed by passage rowid and model id), filled by
//! [`crate::Library::embed_missing_documents`] after an upload and when the embedding
//! engine becomes ready.
//!
//! When hybrid search is off, the embedding engine is missing or not ready, or a call
//! to it fails, search is BM25 only, exactly as without this module (the failure is
//! logged).

use std::collections::HashMap;

use anyhow::Result;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::bundled::PassageKey;
use crate::{HitText, SearchHit};

/// Fusion settings. The defaults were tuned on `evals/retrieval/labels.json` (see
/// `docs/decisions/2026-11-06-hybrid-search.md`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HybridConfig {
    /// Use vectors when they and an embedding engine are available.
    pub enabled: bool,
    /// Reciprocal rank fusion constant.
    pub rrf_k: f64,
    /// Weight of the vector list (the BM25 list has weight 1).
    pub vector_weight: f64,
    /// Vector candidates taken from each database.
    pub vector_candidates: usize,
    /// Score factor for passages of a general reference pack ([`REFERENCE_PACKS`]),
    /// so emergency packs and user documents rank above them on the same question
    /// (`docs/decisions/2026-11-14-reference-pack-weight.md`). Applies to keyword-only
    /// search too.
    pub reference_pack_weight: f64,
    /// With several emergency pack files, scale each file's BM25 to the files'
    /// shared statistics (`idf_scales` in the library;
    /// `docs/decisions/2026-11-15-library-index-connections.md`).
    pub bm25_idf_scale: bool,
}

/// Packs that are general reference, not emergency material. The historical book
/// pack ranks with them (`docs/decisions/2026-11-16-self-reliance-book-pack.md`).
pub const REFERENCE_PACKS: &[&str] = &["wikipedia-full", "self-reliance"];

/// Packs of old books (published before 1931). Their citations carry a "historical
/// book" label, search results tell the model so, and the system prompt asks it to
/// prefer current sources (`docs/decisions/2026-11-16-self-reliance-book-pack.md`).
pub const HISTORICAL_PACKS: &[&str] = &["self-reliance"];

/// Is `pack` one of the [`HISTORICAL_PACKS`]?
pub fn is_historical(pack: Option<&str>) -> bool {
    pack.is_some_and(|p| HISTORICAL_PACKS.contains(&p))
}

impl Default for HybridConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            rrf_k: 20.0,
            vector_weight: 1.5,
            vector_candidates: 100,
            reference_pack_weight: REFERENCE_PACK_WEIGHT,
            bm25_idf_scale: BM25_IDF_SCALE,
        }
    }
}

/// Default [`HybridConfig::reference_pack_weight`].
pub const REFERENCE_PACK_WEIGHT: f64 = 0.5;

/// Default [`HybridConfig::bm25_idf_scale`].
pub const BM25_IDF_SCALE: bool = true;

/// The score factor for a hit from `pack`.
pub(crate) fn pack_factor(pack: Option<&str>, cfg: &HybridConfig) -> f64 {
    match pack {
        Some(p) if REFERENCE_PACKS.contains(&p) => cfg.reference_pack_weight,
        _ => 1.0,
    }
}

/// Scale each hit's score by its pack ([`pack_factor`]) and sort best first again.
pub(crate) fn weigh_packs(hits: &mut [Ranked], cfg: &HybridConfig) {
    for r in hits.iter_mut() {
        r.hit.score *= pack_factor(r.hit.pack.as_deref(), cfg);
    }
    hits.sort_by(|a, b| b.hit.score.total_cmp(&a.hit.score));
}

/// A ranked hit with its database and passage rowid.
#[derive(Debug, Clone)]
pub(crate) struct Ranked {
    pub key: PassageKey,
    pub hit: SearchHit,
}

/// Fuse a BM25 list (best first) with vector candidates (best first, `(key, cosine)`)
/// by reciprocal rank. `lookup` gives hits for vector candidates not in the BM25 list
/// (passages BM25 did not match). Returns best first; `score` is the fused score.
///
/// Reference packs ([`REFERENCE_PACKS`]) are ranked on their own: a passage's rank in
/// each list counts only passages of its own group (reference or not), and each group
/// takes at most `vector_cap` vector candidates. So Wikipedia passages do not push
/// emergency passages down the lists; the reference group's scores are then scaled
/// by [`HybridConfig::reference_pack_weight`] ([`weigh_packs`]).
pub(crate) fn fuse(
    bm25: Vec<Ranked>,
    vectors: &[(PassageKey, f32)],
    mut lookup: HashMap<PassageKey, SearchHit>,
    cfg: &HybridConfig,
    vector_cap: usize,
) -> Vec<Ranked> {
    let is_ref = |h: Option<&SearchHit>| {
        h.and_then(|h| h.pack.as_deref())
            .is_some_and(|p| REFERENCE_PACKS.contains(&p))
    };
    let mut scores: HashMap<PassageKey, f64> = HashMap::new();
    let mut hits: HashMap<PassageKey, SearchHit> = HashMap::new();
    let mut order: Vec<PassageKey> = Vec::new();
    let mut rank = [0usize; 2];
    for r in bm25 {
        let g = is_ref(Some(&r.hit)) as usize;
        rank[g] += 1;
        *scores.entry(r.key).or_default() += 1.0 / (cfg.rrf_k + rank[g] as f64);
        if hits.insert(r.key, r.hit).is_none() {
            order.push(r.key);
        }
    }
    let mut rank = [0usize; 2];
    for (pid, _) in vectors {
        let g = is_ref(hits.get(pid).or_else(|| lookup.get(pid))) as usize;
        if rank[g] >= vector_cap {
            continue;
        }
        rank[g] += 1;
        *scores.entry(*pid).or_default() += cfg.vector_weight / (cfg.rrf_k + rank[g] as f64);
        if !hits.contains_key(pid)
            && let Some(h) = lookup.remove(pid)
        {
            hits.insert(*pid, h);
            order.push(*pid);
        }
    }
    let mut out: Vec<Ranked> = order
        .into_iter()
        .filter_map(|key| {
            let mut hit = hits.remove(&key)?;
            hit.score = scores.get(&key).copied().unwrap_or(0.0);
            Some(Ranked { key, hit })
        })
        .collect();
    // Stable sort: ties keep BM25 order, then vector order.
    weigh_packs(&mut out, cfg);
    out
}

/// Characters of a vector-only hit's text in snippet mode (BM25 hits use FTS5's
/// `snippet()`, which needs a keyword match).
const SNIPPET_CHARS: usize = 240;

/// Search hits for passages by rowid (vector candidates BM25 did not return).
pub(crate) fn load_hits(
    conn: &Connection,
    pids: &[i64],
    text: HitText,
) -> Result<HashMap<i64, SearchHit>> {
    let mut out = HashMap::new();
    if pids.is_empty() {
        return Ok(out);
    }
    // Integers only, so the list is safe to inline.
    let list = pids
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT p.pid, p.article_id, p.idx, a.title, p.text, a.origin, a.pack
         FROM passages p JOIN articles a ON a.id = p.article_id WHERE p.pid IN ({list})"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        let full: String = r.get(4)?;
        let text = match text {
            HitText::Full => full,
            HitText::Snippet => snippet(&full),
        };
        Ok((
            r.get::<_, i64>(0)?,
            SearchHit {
                article_id: r.get(1)?,
                passage: r.get::<_, i64>(2)? as u32,
                title: r.get(3)?,
                text,
                score: 0.0,
                origin: r.get(5)?,
                pack: r.get(6)?,
            },
        ))
    })?;
    for row in rows {
        let (pid, hit) = row?;
        out.insert(pid, hit);
    }
    Ok(out)
}

/// The start of a passage, cut at a word, with an ellipsis when cut.
fn snippet(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= SNIPPET_CHARS {
        return flat;
    }
    let cut: String = flat.chars().take(SNIPPET_CHARS).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if i > SNIPPET_CHARS / 2 => cut[..i].to_string(),
        _ => cut,
    };
    format!("{cut}…")
}

/// `passage_vectors` in the documents index.
pub(crate) fn create_doc_vectors(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS passage_vectors (
             pid   INTEGER PRIMARY KEY,
             model TEXT NOT NULL,
             vec   BLOB NOT NULL
         );",
    )?;
    Ok(())
}

/// Drop the vectors of one article's passages (before its rows are deleted).
pub(crate) fn delete_doc_vectors(conn: &Connection, article_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM passage_vectors WHERE pid IN (SELECT pid FROM passages WHERE article_id = ?1)",
        [article_id],
    )?;
    Ok(())
}

pub(crate) fn encode_f32(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn decode_f32(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

/// Every stored document vector for `model` with `dims` values.
pub(crate) fn load_doc_vectors(
    conn: &Connection,
    model: &str,
    dims: usize,
) -> Result<Vec<(i64, Vec<f32>)>> {
    let mut stmt = conn.prepare("SELECT pid, vec FROM passage_vectors WHERE model = ?1")?;
    let rows = stmt
        .query_map([model], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .map(|(pid, b)| (pid, decode_f32(&b)))
        .filter(|(_, v)| v.len() == dims)
        .collect())
}

/// Passages (pid, title, text) that have no vector for `model`, at most `limit`.
pub(crate) fn missing_doc_vectors(
    conn: &Connection,
    model: &str,
    limit: usize,
) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.pid, a.title, p.text FROM passages p
         JOIN articles a ON a.id = p.article_id
         LEFT JOIN passage_vectors v ON v.pid = p.pid AND v.model = ?1
         WHERE v.pid IS NULL ORDER BY p.pid LIMIT ?2",
    )?;
    Ok(stmt
        .query_map(params![model, limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Store a vector unless the passage changed or went away since it was read.
pub(crate) fn store_doc_vector(
    conn: &Connection,
    pid: i64,
    text: &str,
    model: &str,
    v: &[f32],
) -> Result<bool> {
    let n = conn.execute(
        "INSERT OR REPLACE INTO passage_vectors (pid, model, vec)
         SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM passages WHERE pid = ?1 AND text = ?4)",
        params![pid, model, encode_f32(v), text],
    )?;
    Ok(n > 0)
}

/// Remove vectors whose passage is gone or that belong to another model.
pub(crate) fn prune_doc_vectors(conn: &Connection, model: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM passage_vectors WHERE model != ?1 OR pid NOT IN (SELECT pid FROM passages)",
        [model],
    )?;
    Ok(())
}

/// Best `k` (pid, cosine) of `query` against in-memory vectors, best first.
pub(crate) fn search_doc_vectors(
    vecs: &[(i64, Vec<f32>)],
    query: &[f32],
    k: usize,
) -> Vec<(i64, f32)> {
    let mut top = crate::vectors::TopK::new(k);
    let mut ids: Vec<i64> = Vec::with_capacity(vecs.len());
    for (i, (pid, v)) in vecs.iter().enumerate() {
        let s: f32 = v.iter().zip(query).map(|(a, b)| a * b).sum();
        top.push(s, i as u32);
        ids.push(*pid);
    }
    top.into_sorted()
        .into_iter()
        .map(|(s, i)| (ids[i as usize], s))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(id: &str, p: u32) -> SearchHit {
        SearchHit {
            article_id: id.into(),
            passage: p,
            title: id.into(),
            text: String::new(),
            score: 0.0,
            origin: "library".into(),
            pack: None,
        }
    }

    fn ranked(pid: i64, id: &str) -> Ranked {
        Ranked {
            key: (0, pid),
            hit: hit(id, pid as u32),
        }
    }

    fn keyed<T: Copy>(v: &[(i64, T)]) -> Vec<(PassageKey, T)> {
        v.iter().map(|(p, x)| ((0, *p), *x)).collect()
    }

    fn pids(v: &[Ranked]) -> Vec<i64> {
        v.iter().map(|r| r.key.1).collect()
    }

    #[test]
    fn rrf_rewards_agreement_and_adds_vector_only_passages() {
        let cfg = HybridConfig {
            rrf_k: 60.0,
            vector_weight: 1.0,
            ..HybridConfig::default()
        };
        let bm25 = vec![ranked(1, "a"), ranked(2, "b"), ranked(3, "c")];
        // Vectors: 3 first, then 9 (BM25 never matched it), then 1.
        let vectors = keyed(&[(3, 0.9), (9, 0.8), (1, 0.7)]);
        let lookup: HashMap<PassageKey, SearchHit> = [((0, 9), hit("z", 0))].into_iter().collect();
        let out = fuse(bm25, &vectors, lookup, &cfg, usize::MAX);
        let order = pids(&out);
        // 1: 1/61 + 1/63; 3: 1/63 + 1/61; 2: 1/62; 9: 1/62. Ties keep BM25 order first.
        assert_eq!(order, vec![1, 3, 2, 9]);
        assert!((out[0].hit.score - (1.0 / 61.0 + 1.0 / 63.0)).abs() < 1e-12);
        assert_eq!(out[3].hit.article_id, "z");
    }

    #[test]
    fn vector_weight_and_missing_lookups() {
        let cfg = HybridConfig {
            rrf_k: 60.0,
            vector_weight: 3.0,
            ..HybridConfig::default()
        };
        let out = fuse(
            vec![ranked(1, "a")],
            &keyed(&[(5, 0.9), (6, 0.8)]),
            [((0, 5), hit("v", 0))].into_iter().collect(),
            &cfg,
            usize::MAX,
        );
        // 5 (3/61) beats 1 (1/61); 6 has no row (deleted) and is dropped.
        assert_eq!(pids(&out), vec![5, 1]);
        // A database without vectors gets RRF scores from BM25 alone, so its scores
        // compare with fused lists from the other database.
        let only = fuse(
            vec![ranked(4, "x"), ranked(2, "y")],
            &[],
            HashMap::new(),
            &cfg,
            usize::MAX,
        );
        assert_eq!(pids(&only), vec![4, 2]);
        assert!((only[1].hit.score - 1.0 / 62.0).abs() < 1e-12);
    }

    #[test]
    fn reference_packs_rank_on_their_own_and_below() {
        let cfg = HybridConfig::default();
        let wiki = |pid: i64, id: &str| {
            let mut r = ranked(pid, id);
            r.hit.pack = Some("wikipedia-full".into());
            r
        };
        // BM25: two Wikipedia passages first, then an emergency passage.
        let bm25 = vec![wiki(1, "w1"), wiki(2, "w2"), ranked(3, "e")];
        // Vectors: three Wikipedia passages ahead of the emergency one; cap 2 a group.
        let mut lookup: HashMap<PassageKey, SearchHit> = HashMap::new();
        for (pid, id) in [(7, "w7"), (8, "w8"), (9, "w9")] {
            let mut h = hit(id, 0);
            h.pack = Some("wikipedia-full".into());
            lookup.insert((0, pid), h);
        }
        let vectors = keyed(&[(7, 0.9), (8, 0.8), (9, 0.7), (3, 0.6)]);
        let out = fuse(bm25, &vectors, lookup, &cfg, 2);
        // The emergency passage is first in both of its lists, so it leads.
        assert_eq!(out[0].key, (0, 3));
        let k = cfg.rrf_k;
        let e = 1.0 / (k + 1.0) + cfg.vector_weight / (k + 1.0);
        assert!((out[0].hit.score - e).abs() < 1e-12);
        // Wikipedia scores are scaled down; the third Wikipedia vector is over the cap.
        let w7 = out.iter().find(|r| r.key == (0, 7)).unwrap();
        let w7_score = cfg.vector_weight / (k + 1.0) * cfg.reference_pack_weight;
        assert!((w7.hit.score - w7_score).abs() < 1e-12);
        assert!(out.iter().all(|r| r.key != (0, 9)));
    }

    #[test]
    fn the_historical_pack_ranks_like_a_reference_pack() {
        let cfg = HybridConfig::default();
        assert_eq!(
            pack_factor(Some("self-reliance"), &cfg),
            REFERENCE_PACK_WEIGHT
        );
        assert_eq!(pack_factor(Some("essentials"), &cfg), 1.0);
        assert!(is_historical(Some("self-reliance")));
        assert!(!is_historical(Some("wikipedia-full")));
        assert!(!is_historical(None));
    }

    #[test]
    fn snippets_cut_at_a_word() {
        assert_eq!(snippet("short  text\nhere"), "short text here");
        let long = "word ".repeat(100);
        let s = snippet(&long);
        assert!(
            s.ends_with('…') && s.chars().count() <= SNIPPET_CHARS + 1,
            "{s}"
        );
    }

    #[test]
    fn doc_vector_search_orders_by_cosine() {
        let vecs = vec![
            (10, vec![1.0, 0.0]),
            (11, vec![0.0, 1.0]),
            (12, vec![0.6, 0.8]),
        ];
        let hits = search_doc_vectors(&vecs, &[0.0, 1.0], 2);
        assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), vec![11, 12]);
        assert_eq!(decode_f32(&encode_f32(&[1.5, -2.0])), vec![1.5, -2.0]);
    }
}
