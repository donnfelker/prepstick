//! Sources are built from what the model actually opened, never from what it claims.

use serde::{Deserialize, Serialize};

use crate::Library;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub article_id: String,
    pub passage: Option<u32>,
    pub title: String,
    /// `prep://library/<id>#<passage>`; the UI routes it to the in-app reader.
    pub local_link: String,
    pub source_url: Option<String>,
    pub license: Option<String>,
    pub credit: Option<String>,
}

/// Records every `read_article` / `show_article` call during one answer.
#[derive(Debug, Default, Clone)]
pub struct CitationTracker {
    _private: (),
}

impl CitationTracker {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn record_open(&mut self, _article_id: &str, _passage: Option<u32>) {
        todo!("library agent")
    }
    pub fn build_sources(&self, _library: &Library) -> anyhow::Result<Vec<Source>> {
        todo!("library agent")
    }
}

/// Remove the model's own "Sources:" section from an answer.
pub fn strip_model_sources(_answer: &str) -> String {
    todo!("library agent")
}
