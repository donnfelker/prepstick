//! Tools the model calls through llama-server's OpenAI-compatible tool calling.

use serde_json::Value;

use crate::Library;
use crate::citations::CitationTracker;

/// OpenAI `tools` array: search_library, read_article, show_article.
pub fn definitions() -> Value {
    todo!("library agent")
}

/// Result of running one tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    /// Text returned to the model as the tool message content.
    pub content: String,
    /// For show_article: tell the UI to open this article at this passage.
    pub show: Option<(String, Option<u32>)>,
}

/// Run a tool call by name with its JSON arguments (as the model sent them).
/// Unknown tools and bad arguments return an error message to the model, not an `Err`.
pub fn execute(
    _library: &Library,
    _tracker: &mut CitationTracker,
    _name: &str,
    _arguments: &str,
) -> ToolOutput {
    todo!("library agent")
}

/// System prompt section listing installed packs and how to use the tools.
pub fn system_prompt(_library: &Library) -> anyhow::Result<String> {
    todo!("library agent")
}
