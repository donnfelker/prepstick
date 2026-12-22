//! What the server needs from the library, behind a trait so tests can use a fake
//! and the chat pipeline does not depend on the library's storage.
//!
//! [`RealLibrary`] forwards to `prepstick_library`. All methods block; the server
//! calls them on `spawn_blocking`, so a panic in the library becomes a request error
//! instead of taking the server down.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use prepstick_library::citations::{CitationTracker, Source};
use prepstick_library::tools::ToolOutput;
use prepstick_library::{
    Article, ArticleInfo, ArticleQuery, DocumentInfo, Library, Original, PackInfo, SearchHit,
};
use serde_json::Value;

use crate::browse::{self, BrowseArticle, BrowseCategory, BrowsePage, BrowseQuery};
use crate::judge::JudgePassage;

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
    /// The source line for one passage, for answers that quote the library without the
    /// model (the topic guard, `crate::guard`). `None` when the article is not here.
    fn source_for(&self, _article_id: &str, _passage: u32) -> anyhow::Result<Option<Source>> {
        Ok(None)
    }

    // Browse index (docs/api.md "Library browse"). Defaults are empty so fakes that
    // do not browse still compile. User documents are listed by the server itself.

    /// Categories of one pack, or of every pack. Articles without a category count
    /// under [`crate::browse::OTHER_CATEGORY`].
    fn categories(&self, _pack: Option<&str>) -> anyhow::Result<Vec<BrowseCategory>> {
        Ok(Vec::new())
    }
    /// One page of articles, sorted by title. `pack = "documents"` lists the user's
    /// documents (the default does only that, from `list_documents`).
    fn list_articles(&self, query: &BrowseQuery) -> anyhow::Result<BrowsePage> {
        if query.pack.as_deref() == Some(browse::DOCUMENTS_PACK) {
            return Ok(browse::documents_page(&self.list_documents()?, query));
        }
        Ok(BrowsePage::default())
    }
    /// Article count per first letter ("A" to "Z", "#"). Same `pack` rules as
    /// `list_articles`.
    fn letter_counts(
        &self,
        pack: Option<&str>,
        _category: Option<&str>,
    ) -> anyhow::Result<BTreeMap<String, u64>> {
        if pack == Some(browse::DOCUMENTS_PACK) {
            return Ok(browse::document_letters(&self.list_documents()?));
        }
        Ok(BTreeMap::new())
    }
    /// Browse category of one article, if it has one.
    fn article_category(&self, _id: &str) -> anyhow::Result<Option<String>> {
        Ok(None)
    }
    /// The source file kept in the article's pack (a PDF), if any.
    fn original(&self, _id: &str) -> anyhow::Result<Option<Original>> {
        Ok(None)
    }
    /// The PDF page a passage of the article starts on, if known.
    fn passage_page(&self, _id: &str, _passage: u32) -> anyhow::Result<Option<u32>> {
        Ok(None)
    }
    /// The real library, for hybrid search setup (vectors, embedding engine). Fakes
    /// have none and always search by keyword.
    fn hybrid(&self) -> Option<Arc<Library>> {
        None
    }
}

/// Tools for one assistant answer.
pub trait AnswerTools: Send {
    fn execute(&mut self, name: &str, arguments: &str) -> ToolOutput;
    /// Sources for the finished `answer`: articles this answer saw whose wording the
    /// answer matches (`CitationTracker::grounded_sources`).
    fn sources(&self, answer: &str) -> anyhow::Result<Vec<Source>>;
    /// Passages this answer was shown, the articles that best match `answer` first,
    /// for the self-check judge (`crate::judge`). One entry per passage.
    fn judge_passages(&self, _answer: &str) -> Vec<JudgePassage> {
        Vec::new()
    }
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
    fn hybrid(&self) -> Option<Arc<Library>> {
        Some(Arc::clone(&self.lib))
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
    fn source_for(&self, article_id: &str, passage: u32) -> anyhow::Result<Option<Source>> {
        prepstick_library::citations::source_for(&self.lib, article_id, Some(passage))
    }
    fn new_answer(&self) -> Box<dyn AnswerTools> {
        Box::new(RealAnswer {
            lib: Arc::clone(&self.lib),
            tracker: CitationTracker::new(),
        })
    }
    fn categories(&self, pack: Option<&str>) -> anyhow::Result<Vec<BrowseCategory>> {
        Ok(self
            .lib
            .categories(pack)?
            .into_iter()
            .map(|c| BrowseCategory {
                pack: c.pack,
                name: c.name,
                article_count: c.article_count,
            })
            .collect())
    }
    fn list_articles(&self, q: &BrowseQuery) -> anyhow::Result<BrowsePage> {
        let page = self.lib.list_articles(&ArticleQuery {
            pack: q.pack.clone(),
            category: q.category.clone(),
            letter: q.letter.clone(),
            title_prefix: q.title_prefix.clone(),
            offset: q.offset,
            limit: q.limit,
        })?;
        Ok(BrowsePage {
            total: page.total,
            articles: page.articles.into_iter().map(browse_article).collect(),
        })
    }
    fn letter_counts(
        &self,
        pack: Option<&str>,
        category: Option<&str>,
    ) -> anyhow::Result<BTreeMap<String, u64>> {
        self.lib.letter_counts(pack, category)
    }
    fn article_category(&self, id: &str) -> anyhow::Result<Option<String>> {
        Ok(self.lib.article_info(id)?.and_then(|i| i.category))
    }
    fn original(&self, id: &str) -> anyhow::Result<Option<Original>> {
        self.lib.original(id)
    }
    fn passage_page(&self, id: &str, passage: u32) -> anyhow::Result<Option<u32>> {
        self.lib.passage_page(id, passage)
    }
}

fn browse_article(a: ArticleInfo) -> BrowseArticle {
    BrowseArticle {
        id: a.id,
        title: a.title,
        pack: a.pack,
        category: a.category,
        source_url: a.source_url,
        license: a.license,
        credit: a.credit,
        origin: a.origin,
        passage_count: a.passage_count,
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
        let report = self.tracker.grounding(&self.lib, answer)?;
        dump_grounding(&self.tracker, answer);
        // One line per answer, so the threshold can be re-measured from the log.
        if !report.is_empty() {
            let scores: Vec<String> = report
                .iter()
                .map(|g| {
                    format!(
                        "{}#{}={:.3}/{}{}",
                        g.article_id,
                        g.passage,
                        g.score,
                        g.distinctive,
                        if g.is_source() { "*" } else { "" }
                    )
                })
                .collect();
            tracing::info!("grounding: {}", scores.join(" "));
        }
        prepstick_library::citations::sources_for(&self.lib, &report)
    }
    fn judge_passages(&self, answer: &str) -> Vec<JudgePassage> {
        let shown = self.tracker.shown();
        // Articles in order of how well the answer matches them; any not scored after.
        let mut order: Vec<(String, f64)> = self
            .tracker
            .grounding(&self.lib, answer)
            .unwrap_or_default()
            .into_iter()
            .map(|g| (g.article_id, g.score))
            .collect();
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut ids: Vec<String> = order.into_iter().map(|(id, _)| id).collect();
        for p in shown {
            if !ids.contains(&p.article_id) {
                ids.push(p.article_id.clone());
            }
        }
        let mut out: Vec<JudgePassage> = Vec::new();
        for id in ids {
            let title = self
                .lib
                .article_info(&id)
                .ok()
                .flatten()
                .map(|i| i.title)
                .unwrap_or_else(|| id.clone());
            for p in shown.iter().filter(|p| p.article_id == id) {
                // The same passage can be shown twice (a search hit, then a read); keep
                // the longer text.
                match out
                    .iter_mut()
                    .find(|o| o.article_id == id && o.passage == p.passage)
                {
                    Some(o) if o.text.len() < p.text.len() => o.text = p.text.clone(),
                    Some(_) => {}
                    None => out.push(JudgePassage {
                        article_id: id.clone(),
                        title: title.clone(),
                        passage: p.passage,
                        text: p.text.clone(),
                    }),
                }
            }
        }
        out
    }
}

/// Measurement aid: with `PREPSTICK_GROUNDING_DUMP=<file>` set, append one JSON line per
/// answer (the answer and every passage shown to the model) so the sources threshold
/// can be re-measured offline. Off by default; nothing is written without the variable.
fn dump_grounding(tracker: &CitationTracker, answer: &str) {
    let Some(path) = std::env::var_os("PREPSTICK_GROUNDING_DUMP") else {
        return;
    };
    let shown: Vec<Value> = tracker
        .shown()
        .iter()
        .map(|p| {
            serde_json::json!({
                "article_id": p.article_id,
                "passage": p.passage,
                "view": p.view,
                "text": p.text,
            })
        })
        .collect();
    let line = serde_json::json!({
        "answer": answer,
        "general": tracker.is_general(),
        "shown": shown,
    });
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{line}");
    }
}
