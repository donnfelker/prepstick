//! What the server needs from the library, behind a trait so tests can use a fake
//! and the chat pipeline does not depend on the library's storage.
//!
//! [`RealLibrary`] forwards to `prepstick_library`. All methods block; the server
//! calls them on `spawn_blocking`, so a panic in the library becomes a request error
//! instead of taking the server down.

use std::path::Path;
use std::sync::Arc;

use prepstick_library::citations::{CitationTracker, Source};
use prepstick_library::tools::ToolOutput;
use prepstick_library::{Article, DocumentInfo, Library, PackInfo, SearchHit};
use serde_json::Value;

pub trait LibraryBackend: Send + Sync + 'static {
    fn packs(&self) -> anyhow::Result<Vec<PackInfo>>;
    fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<SearchHit>>;
    fn read_article(&self, id: &str) -> anyhow::Result<Option<Article>>;
    fn add_document(&self, path: &Path) -> anyhow::Result<DocumentInfo>;
    fn sync_documents(&self, dir: &Path) -> anyhow::Result<()>;
    fn list_documents(&self) -> anyhow::Result<Vec<DocumentInfo>>;
    fn remove_document(&self, id: &str) -> anyhow::Result<()>;
    /// OpenAI `tools` array.
    fn tool_definitions(&self) -> Value;
    /// System prompt section about the installed packs and tools.
    fn tools_system_prompt(&self) -> anyhow::Result<String>;
    /// Remove the model's own "Sources:" section.
    fn strip_model_sources(&self, answer: &str) -> String;
    /// Tool runner for one answer, with its own citation tracker.
    fn new_answer(&self) -> Box<dyn AnswerTools>;
}

/// Tools for one assistant answer.
pub trait AnswerTools: Send {
    fn execute(&mut self, name: &str, arguments: &str) -> ToolOutput;
    /// Sources for the finished `answer`: articles this answer saw whose wording the
    /// answer matches (`CitationTracker::grounded_sources`).
    fn sources(&self, answer: &str) -> anyhow::Result<Vec<Source>>;
}

pub struct RealLibrary {
    lib: Arc<Library>,
}

impl RealLibrary {
    pub fn open(library_index: &Path, documents_index: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            lib: Arc::new(Library::open(library_index, documents_index)?),
        })
    }
}

impl LibraryBackend for RealLibrary {
    fn packs(&self) -> anyhow::Result<Vec<PackInfo>> {
        self.lib.packs()
    }
    fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<SearchHit>> {
        self.lib.search(query, limit)
    }
    fn read_article(&self, id: &str) -> anyhow::Result<Option<Article>> {
        self.lib.read_article(id)
    }
    fn add_document(&self, path: &Path) -> anyhow::Result<DocumentInfo> {
        self.lib.add_document(path)
    }
    fn sync_documents(&self, dir: &Path) -> anyhow::Result<()> {
        self.lib.sync_documents(dir)
    }
    fn list_documents(&self) -> anyhow::Result<Vec<DocumentInfo>> {
        self.lib.list_documents()
    }
    fn remove_document(&self, id: &str) -> anyhow::Result<()> {
        self.lib.remove_document(id)
    }
    fn tool_definitions(&self) -> Value {
        prepstick_library::tools::definitions()
    }
    fn tools_system_prompt(&self) -> anyhow::Result<String> {
        prepstick_library::tools::system_prompt(&self.lib)
    }
    fn strip_model_sources(&self, answer: &str) -> String {
        prepstick_library::citations::strip_model_sources(answer)
    }
    fn new_answer(&self) -> Box<dyn AnswerTools> {
        Box::new(RealAnswer {
            lib: Arc::clone(&self.lib),
            tracker: CitationTracker::new(),
        })
    }
}

struct RealAnswer {
    lib: Arc<Library>,
    tracker: CitationTracker,
}

impl AnswerTools for RealAnswer {
    fn execute(&mut self, name: &str, arguments: &str) -> ToolOutput {
        prepstick_library::tools::execute(&self.lib, &mut self.tracker, name, arguments)
    }
    fn sources(&self, answer: &str) -> anyhow::Result<Vec<Source>> {
        self.tracker.grounded_sources(&self.lib, answer)
    }
}
