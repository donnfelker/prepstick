//! `eval retrieval`: search-only benchmark (no chat model).
//!
//! Runs every labeled query in `evals/retrieval/labels.json` through the same path
//! `search_library` uses (`prepstick_library::tools::search_hits`: synonyms, source
//! weights, at most two passages per article) and scores the result list against
//! the labeled article ids:
//!
//! - recall@k: share of a query's labeled articles found in the first k passages;
//! - hit@k: the query has at least one labeled article in the first k passages;
//! - MRR: mean of 1 / rank of the first passage from a labeled article (0 if none in
//!   the first 10).
//!
//! Queries with no labels (answer not in the library) are listed but not scored.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::Args;
use prepstick_library::Library;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Args)]
pub struct RetrievalArgs {
    /// Labeled queries.
    #[arg(long, default_value = "evals/retrieval/labels.json")]
    pub labels: Vec<PathBuf>,
    /// Built library folder (its index/ folder: per-pack files, or library.sqlite).
    #[arg(long, default_value = "dev-stick/library")]
    pub library: PathBuf,
    /// Only these sets (tuning, paraphrase, round3). Default: every set.
    #[arg(long)]
    pub set: Vec<String>,
    /// Hybrid search: a vector file, or a folder of per-pack vector files (usually
    /// the library's index/ folder). Default: none, BM25 only.
    #[arg(long)]
    pub vectors: Option<PathBuf>,
    /// Hybrid search: base URL of a llama-server started with --embedding.
    #[arg(long)]
    pub embed_url: Option<String>,
    /// Hybrid search: API key for the embedding server.
    #[arg(long)]
    pub embed_key: Option<String>,
    /// Reciprocal rank fusion constant k.
    #[arg(long)]
    pub rrf_k: Option<f64>,
    /// Weight of the vector list in the fusion (BM25 has weight 1).
    #[arg(long)]
    pub vector_weight: Option<f64>,
    /// Vector candidates per database.
    #[arg(long)]
    pub vector_candidates: Option<usize>,
    /// Score factor for reference packs (the Full Wikipedia pack).
    #[arg(long)]
    pub reference_weight: Option<f64>,
    /// Scale emergency pack files' BM25 to shared statistics (`HybridConfig::bm25_idf_scale`).
    #[arg(long)]
    pub bm25_idf_scale: Option<bool>,
    /// A label for this run, stored in the output.
    #[arg(long, default_value = "bm25")]
    pub name: String,
    /// Write the full result here (JSON).
    #[arg(long)]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct LabelFile {
    queries: Vec<LabeledQuery>,
}

#[derive(Debug, Clone, Deserialize)]
struct LabeledQuery {
    id: String,
    set: String,
    query: String,
    #[serde(default)]
    relevant: Option<Vec<String>>,
    /// Paraphrases reuse the labels of this query.
    #[serde(default)]
    of: Option<String>,
}

pub fn retrieval(args: RetrievalArgs) -> Result<()> {
    let mut queries: Vec<LabeledQuery> = Vec::new();
    for path in &args.labels {
        let f: LabelFile = serde_json::from_slice(
            &std::fs::read(path).with_context(|| format!("reading {}", path.display()))?,
        )
        .with_context(|| format!("parsing {}", path.display()))?;
        queries.extend(f.queries);
    }
    let by_id: BTreeMap<String, Vec<String>> = queries
        .iter()
        .filter_map(|q| q.relevant.clone().map(|r| (q.id.clone(), r)))
        .collect();
    let mut resolved = Vec::new();
    for q in &queries {
        if !args.set.is_empty() && !args.set.contains(&q.set) {
            continue;
        }
        let relevant = match (&q.relevant, &q.of) {
            (Some(r), _) => r.clone(),
            (None, Some(of)) => match by_id.get(of) {
                Some(r) => r.clone(),
                None => bail!("{}: labels of {of} not found", q.id),
            },
            (None, None) => bail!("{}: no labels and no `of`", q.id),
        };
        resolved.push((q.clone(), relevant));
    }

    let docs = std::env::temp_dir().join(format!(
        "prepstick-retrieval-documents-{}.sqlite",
        std::process::id()
    ));
    let library = Library::open(&args.library.join("index"), &docs)?;
    crate::hybrid::configure(&library, &args)?;

    let mut rows = Vec::new();
    let mut ms = Vec::new();
    for (q, relevant) in &resolved {
        let rel: HashSet<&str> = relevant.iter().map(String::as_str).collect();
        let started = Instant::now();
        let top5 = prepstick_library::tools::search_hits(&library, &q.query, 5)?;
        ms.push(started.elapsed().as_secs_f64() * 1000.0);
        let top10 = prepstick_library::tools::search_hits(&library, &q.query, 10)?;
        let ids5: Vec<&str> = top5.iter().map(|h| h.article_id.as_str()).collect();
        let ids10: Vec<&str> = top10.iter().map(|h| h.article_id.as_str()).collect();
        let found = |ids: &[&str]| -> usize {
            ids.iter()
                .copied()
                .filter(|a| rel.contains(a))
                .collect::<HashSet<_>>()
                .len()
        };
        let first = ids10.iter().position(|a| rel.contains(a));
        rows.push(json!({
            "id": q.id,
            "set": q.set,
            "query": q.query,
            "scored": !rel.is_empty(),
            "relevant": relevant,
            "found5": found(&ids5),
            "found10": found(&ids10),
            "first_rank": first.map(|r| r + 1),
            "top10": top10.iter().map(|h| format!("{}#{}", h.article_id, h.passage)).collect::<Vec<_>>(),
        }));
    }
    let _ = std::fs::remove_file(&docs);
    let _ = std::fs::remove_file(docs.with_extension("sqlite-wal"));
    let _ = std::fs::remove_file(docs.with_extension("sqlite-shm"));

    let mut sets: Vec<String> = rows
        .iter()
        .filter_map(|r| r["set"].as_str().map(str::to_string))
        .collect();
    sets.sort();
    sets.dedup();
    let mut summary = serde_json::Map::new();
    for set in &sets {
        let scored: Vec<&Value> = rows
            .iter()
            .filter(|r| r["set"] == set.as_str() && r["scored"] == true)
            .collect();
        summary.insert(set.clone(), metrics(&scored));
    }
    ms.sort_by(f64::total_cmp);
    let pct = |p: f64| {
        ms.get(((ms.len() as f64 - 1.0) * p).round() as usize)
            .copied()
    };
    let out = json!({
        "schema": 1,
        "created": chrono::Utc::now().to_rfc3339(),
        "name": args.name,
        "hybrid": crate::hybrid::describe(&library),
        "index_files": library.index_files(),
        "config": library.hybrid_config(),
        "search_ms_p50": pct(0.5).map(round1),
        "search_ms_p90": pct(0.9).map(round1),
        "summary": summary,
        "results": rows,
    });
    eprintln!("{}", serde_json::to_string_pretty(&out["summary"])?);
    eprintln!(
        "search_hits(5) latency p50 {} ms, p90 {} ms",
        out["search_ms_p50"], out["search_ms_p90"]
    );
    if let Some(path) = &args.out {
        crate::write_json(path, &out)?;
        eprintln!("wrote {}", path.display());
    }
    Ok(())
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn metrics(rows: &[&Value]) -> Value {
    let n = rows.len();
    if n == 0 {
        return json!({ "queries": 0 });
    }
    let mut r5 = 0.0;
    let mut r10 = 0.0;
    let mut h5 = 0usize;
    let mut h10 = 0usize;
    let mut mrr = 0.0;
    for r in rows {
        let rel = r["relevant"].as_array().map_or(0, Vec::len).max(1) as f64;
        let f5 = r["found5"].as_u64().unwrap_or(0) as f64;
        let f10 = r["found10"].as_u64().unwrap_or(0) as f64;
        r5 += f5 / rel;
        r10 += f10 / rel;
        h5 += usize::from(f5 > 0.0);
        h10 += usize::from(f10 > 0.0);
        if let Some(rank) = r["first_rank"].as_u64() {
            mrr += 1.0 / rank as f64;
        }
    }
    let n_f = n as f64;
    json!({
        "queries": n,
        "recall@5": round3(r5 / n_f),
        "recall@10": round3(r10 / n_f),
        "hit@5": round3(h5 as f64 / n_f),
        "hit@10": round3(h10 as f64 / n_f),
        "mrr@10": round3(mrr / n_f),
    })
}
