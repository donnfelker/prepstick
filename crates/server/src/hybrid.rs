//! Hybrid search wiring: follows the embedding engine's state and points the library
//! at it, and embeds user documents in the background.
//!
//! The launcher runs a second llama-server with the embedding model named in
//! `models/manifest.json` (`embedding`). When it is ready and its model matches the
//! one the library's vector files (`library/index/<pack>.vectors.bin`) were built with,
//! the library embeds queries with it
//! and fuses vector and BM25 results. Any other state means keyword search only.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use prepstick_common::EngineState;
use prepstick_library::Library;
use prepstick_library::embed::HttpEmbedder;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::state::AppState;

/// Per-call limit for the embedding engine. A query takes milliseconds; a batch of
/// document passages on a slow CPU can take seconds.
const EMBED_TIMEOUT: Duration = Duration::from_secs(30);

/// Follow `rx` until it closes, setting or clearing the library's embedder.
pub(crate) async fn watch_engine(state: Arc<AppState>, mut rx: watch::Receiver<EngineState>) {
    let Some(lib) = state.library.as_ref().and_then(|l| l.hybrid()) else {
        return;
    };
    let expected = state
        .manifest
        .as_ref()
        .and_then(|m| m.embedding.as_ref())
        .map(|e| e.sha256.clone());
    loop {
        let engine = rx.borrow_and_update().clone();
        match engine {
            EngineState::Ready { base_url, .. } => {
                if connect(&lib, &base_url, &state.token, expected.as_deref()) {
                    embed_documents(&state);
                }
            }
            _ => lib.clear_embedder(),
        }
        if rx.changed().await.is_err() {
            lib.clear_embedder();
            return;
        }
    }
}

fn connect(lib: &Library, base_url: &str, token: &str, expected_sha: Option<&str>) -> bool {
    let Some(spec) = lib.vector_model() else {
        tracing::warn!("the embedding engine is running but the library has no vectors");
        return false;
    };
    if expected_sha.is_some_and(|s| s != spec.model_sha256) {
        tracing::error!(
            "the library vectors were made with {} ({}), not the manifest's embedding model; using keyword search",
            spec.model_id,
            spec.model_sha256
        );
        return false;
    }
    let embedder =
        match HttpEmbedder::from_base_url(base_url, Some(token.to_string()), EMBED_TIMEOUT) {
            Ok(e) => e,
            Err(e) => {
                tracing::error!("embedding engine address: {e:#}");
                return false;
            }
        };
    match lib.set_embedder(spec.clone(), Arc::new(embedder)) {
        Ok(()) => {
            tracing::info!(model = spec.model_id, "hybrid search on");
            true
        }
        Err(e) => {
            tracing::error!("hybrid search off: {e:#}");
            false
        }
    }
}

/// Embed user document passages that have no vector yet, on a blocking thread. One
/// run at a time; a call during a run makes it go once more at the end.
pub(crate) fn embed_documents(state: &Arc<AppState>) {
    let Some(lib) = state.library.as_ref().and_then(|l| l.hybrid()) else {
        return;
    };
    state.embed_docs_again.store(true, Ordering::SeqCst);
    if state.embed_docs_running.swap(true, Ordering::SeqCst) {
        return;
    }
    let state = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        while state.embed_docs_again.swap(false, Ordering::SeqCst) {
            match lib.embed_missing_documents() {
                Ok(0) => {}
                Ok(n) => tracing::info!("embedded {n} document passages"),
                Err(e) => tracing::warn!(
                    "embedding documents failed (keyword search still finds them): {e:#}"
                ),
            }
        }
        state.embed_docs_running.store(false, Ordering::SeqCst);
    });
}

/// `library.search` in `/api/status`.
pub(crate) fn status(state: &AppState) -> Value {
    match state.library.as_ref().and_then(|l| l.hybrid()) {
        Some(lib) => {
            let s = lib.hybrid_status();
            json!({
                "mode": if s.active { "hybrid" } else { "keyword" },
                "embedding_model": s.embedder,
                "library_vectors": s.library_vector_count,
            })
        }
        None => json!({ "mode": "keyword", "embedding_model": null, "library_vectors": 0 }),
    }
}
