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

use std::path::Path;

use serde::{Deserialize, Serialize};

pub mod citations;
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentInfo {
    pub id: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub passage_count: u32,
    pub added_at: String,
}

pub struct Library {
    _private: (),
}

impl Library {
    pub fn open(_library_index: &Path, _documents_index: &Path) -> anyhow::Result<Self> {
        todo!("library agent")
    }
    pub fn packs(&self) -> anyhow::Result<Vec<PackInfo>> {
        todo!("library agent")
    }
    pub fn search(&self, _query: &str, _limit: usize) -> anyhow::Result<Vec<SearchHit>> {
        todo!("library agent")
    }
    pub fn read_article(&self, _id: &str) -> anyhow::Result<Option<Article>> {
        todo!("library agent")
    }
    /// Chunk and index a file already copied into `data/documents/` (PDF, .txt, .md).
    pub fn add_document(&self, _path: &Path) -> anyhow::Result<DocumentInfo> {
        todo!("library agent")
    }
    /// Index any files in `dir` that are new or changed, and drop rows for files that are gone.
    pub fn sync_documents(&self, _dir: &Path) -> anyhow::Result<()> {
        todo!("library agent")
    }
    pub fn list_documents(&self) -> anyhow::Result<Vec<DocumentInfo>> {
        todo!("library agent")
    }
    /// Removes the index rows; the caller deletes the file.
    pub fn remove_document(&self, _id: &str) -> anyhow::Result<()> {
        todo!("library agent")
    }
}
