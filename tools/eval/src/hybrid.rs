//! Hybrid search setup for `eval retrieval`.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use prepstick_library::Library;
use prepstick_library::embed::HttpEmbedder;
use serde_json::{Value, json};

use crate::retrieval::RetrievalArgs;

/// Attach vectors and an embedding engine to `library` when the arguments ask for it.
/// Without `--vectors` the library stays BM25 only.
pub fn configure(library: &Library, args: &RetrievalArgs) -> Result<()> {
    let mut cfg = library.hybrid_config();
    if let Some(w) = args.reference_weight {
        cfg.reference_pack_weight = w;
    }
    if let Some(p) = args.bm25_idf_scale {
        cfg.bm25_idf_scale = p;
    }
    library.set_hybrid_config(cfg);
    let Some(path) = &args.vectors else {
        return Ok(());
    };
    let meta = library.attach_vectors(path)?;
    let url = args
        .embed_url
        .as_deref()
        .context("--vectors needs --embed-url (a llama-server --embedding on 127.0.0.1)")?;
    let embedder =
        HttpEmbedder::from_base_url(url, args.embed_key.clone(), Duration::from_secs(30))?;
    library.set_embedder(meta.model.clone(), Arc::new(embedder))?;
    let mut cfg = library.hybrid_config();
    if let Some(k) = args.rrf_k {
        cfg.rrf_k = k;
    }
    if let Some(w) = args.vector_weight {
        cfg.vector_weight = w;
    }
    if let Some(n) = args.vector_candidates {
        cfg.vector_candidates = n;
    }
    library.set_hybrid_config(cfg);
    eprintln!(
        "hybrid: {} vectors in {} files from {} ({} dims, {:?}), {:?}",
        meta.count,
        meta.files.len(),
        meta.model.model_id,
        meta.model.dims,
        meta.quant,
        cfg
    );
    Ok(())
}

pub fn describe(library: &Library) -> Value {
    match library.hybrid_status() {
        s if s.active => json!({
            "status": s,
            "vector_model": library.vector_model(),
        }),
        _ => json!(null),
    }
}
