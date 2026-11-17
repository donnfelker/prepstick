//! Tools the model calls through llama-server's OpenAI-compatible tool calling.
//!
//! Output is kept compact so a small model's context is not flooded: search returns
//! at most [`SEARCH_HITS`] passages (at most two per article) cut to
//! [`SEARCH_TEXT_CHARS`] characters, and `read_article` returns at most
//! [`READ_BUDGET_CHARS`] characters, centred on the requested passage when the
//! article is longer than that.

use serde_json::{Map, Value, json};

use crate::citations::CitationTracker;
use crate::{HitText, Library};

/// Passages returned by one `search_library` call.
pub const SEARCH_HITS: usize = 5;
/// Characters of passage text per search hit.
pub const SEARCH_TEXT_CHARS: usize = 500;
/// Characters of article text per `read_article` call.
pub const READ_BUDGET_CHARS: usize = 6000;
/// Search hits from the same article.
pub const PER_ARTICLE: usize = 2;

pub const SEARCH_LIBRARY: &str = "search_library";
pub const READ_ARTICLE: &str = "read_article";
pub const SHOW_ARTICLE: &str = "show_article";
pub const NO_LIBRARY_MATCH: &str = "no_library_match";

/// OpenAI `tools` array: search_library, read_article, show_article.
pub fn definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": SEARCH_LIBRARY,
                "description": "Search the offline library and the user's documents. Returns short passages with article ids. Search before answering.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {
                            "type": "string",
                            "description": "A few keywords, for example: boil water emergency"
                        }
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": READ_ARTICLE,
                "description": "Read an article from the library by its id. Read an article before you use it in an answer.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": {
                            "type": "string",
                            "description": "Article id from search_library results"
                        },
                        "passage": {
                            "type": "integer",
                            "description": "Optional passage number to start near, from search_library results"
                        }
                    },
                    "required": ["id"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": SHOW_ARTICLE,
                "description": "Open an article for the user to see, at a passage.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "description": "Article id" },
                        "passage": { "type": "integer", "description": "Passage number" }
                    },
                    "required": ["id"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": NO_LIBRARY_MATCH,
                "description": "Call this when search_library found nothing that answers the question. Then answer from general knowledge.",
                "parameters": { "type": "object", "properties": {} }
            }
        }
    ])
}

/// Result of running one tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    /// Text returned to the model as the tool message content.
    pub content: String,
    /// For show_article: tell the UI to open this article at this passage.
    pub show: Option<(String, Option<u32>)>,
}

impl ToolOutput {
    fn text(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            show: None,
        }
    }
}

/// Run a tool call by name with its JSON arguments (as the model sent them).
/// Unknown tools and bad arguments return an error message to the model, not an `Err`.
pub fn execute(
    library: &Library,
    tracker: &mut CitationTracker,
    name: &str,
    arguments: &str,
) -> ToolOutput {
    let args = parse_arguments(arguments);
    match normalize_name(name).as_str() {
        SEARCH_LIBRARY => search(library, tracker, &args),
        READ_ARTICLE => read(library, tracker, &args),
        SHOW_ARTICLE => show(library, tracker, &args),
        NO_LIBRARY_MATCH => {
            tracker.mark_general();
            ToolOutput::text(
                "Noted. Say in one short sentence that the library has nothing on this, then answer from general knowledge. Do not add a warning; the app shows one.".to_string(),
            )
        }
        _ => ToolOutput::text(format!(
            "Error: there is no tool named \"{}\". Use search_library, read_article, show_article, or no_library_match.",
            name.trim()
        )),
    }
}

/// A short UI label for a tool call, like `Searching the library for “water”`.
pub fn label(name: &str, arguments: &str) -> String {
    let args = parse_arguments(arguments);
    match normalize_name(name).as_str() {
        SEARCH_LIBRARY => match string_arg(&args, QUERY_KEYS) {
            Some(q) => format!("Searching the library for “{}”", truncate(&q, 60)),
            None => "Searching the library".to_string(),
        },
        READ_ARTICLE => "Reading an article".to_string(),
        SHOW_ARTICLE => "Opening an article".to_string(),
        NO_LIBRARY_MATCH => {
            "Nothing in the library on this. Answering from general knowledge".to_string()
        }
        _ => "Using a tool".to_string(),
    }
}

/// System prompt section listing installed packs and how to use the tools.
pub fn system_prompt(library: &Library) -> anyhow::Result<String> {
    let packs = library.packs()?;
    let docs = library.list_documents()?.len();
    let mut s = String::from("You have an offline library you can search with tools.\n");
    if packs.is_empty() {
        s.push_str("No library packs are installed.\n");
    } else {
        let list = packs
            .iter()
            .map(|p| format!("{} ({} articles, {})", p.name, p.article_count, p.date))
            .collect::<Vec<_>>()
            .join("; ");
        s.push_str(&format!("Installed packs: {list}.\n"));
    }
    if docs > 0 {
        s.push_str(&format!(
            "The user added {docs} document{} of their own. Search covers them too.\n",
            if docs == 1 { "" } else { "s" }
        ));
    }
    s.push_str(
        "Rules:\n\
         1. Before you answer, call search_library with a few keywords.\n\
         2. Call read_article on the best result before you use it.\n\
         3. When you use an article, stick to what it says.\n\
         4. If the results do not answer the question, call no_library_match, then answer from general knowledge. Do not mention the library or add a warning; the app shows one.\n\
         5. Do not write a sources list. The app adds sources from the articles you read.\n",
    );
    if packs
        .iter()
        .any(|p| crate::hybrid::is_historical(Some(&p.id)))
    {
        s.push_str(HISTORICAL_RULE);
    }
    Ok(s)
}

/// The system prompt rule added when a historical book pack is installed
/// (`docs/decisions/2026-11-16-self-reliance-book-pack.md`).
pub const HISTORICAL_RULE: &str = "6. Results marked (historical book) come from books published before 1931. Prefer a current source when one covers the question. If you use a historical book, say the method is historical and may be unsafe or out of date today, especially for food preservation.\n";

/// Marks a historical book in `search_library` results.
pub const HISTORICAL_MARK: &str = " (historical book)";

/// The line `read_article` adds for an article from a historical book.
pub const HISTORICAL_NOTE: &str = "Historical book, published before 1931. Its methods may be unsafe or out of date; prefer a current source and say when a method is historical.\n";

const QUERY_KEYS: &[&str] = &[
    "query", "q", "search", "text", "keywords", "terms", "question",
];
const ID_KEYS: &[&str] = &[
    "id",
    "article_id",
    "articleId",
    "article",
    "doc_id",
    "document_id",
];
const PASSAGE_KEYS: &[&str] = &[
    "passage",
    "passage_index",
    "passage_id",
    "index",
    "p",
    "idx",
];

/// The passages `search_library` shows for `query`: the first `count` full-text hits,
/// at most [`PER_ARTICLE`] per article. `count` is [`SEARCH_HITS`] in the app; the
/// retrieval benchmark (`eval retrieval`) also asks for 10.
pub fn search_hits(
    library: &Library,
    query: &str,
    count: usize,
) -> anyhow::Result<Vec<crate::SearchHit>> {
    let hits = library.search_with(query, count * 4, HitText::Full)?;
    let mut per_article: std::collections::HashMap<String, usize> = Default::default();
    Ok(hits
        .into_iter()
        .filter(|h| {
            let n = per_article.entry(h.article_id.clone()).or_default();
            *n += 1;
            *n <= PER_ARTICLE
        })
        .take(count)
        .collect())
}

fn search(library: &Library, tracker: &mut CitationTracker, args: &Args) -> ToolOutput {
    let Some(query) = string_arg(args, QUERY_KEYS) else {
        return ToolOutput::text(
            "Error: search_library needs a query, for example {\"query\": \"boil water\"}.",
        );
    };
    let hits = match search_hits(library, &query, SEARCH_HITS) {
        Ok(h) => h,
        Err(e) => return ToolOutput::text(format!("Error: search failed: {e}")),
    };
    if hits.is_empty() {
        return ToolOutput::text(format!(
            "No results for \"{}\". Try other keywords. If nothing fits, tell the user the library has nothing on this.",
            truncate(&query, 100)
        ));
    }
    let mut out = format!("Results for \"{}\":\n", truncate(&query, 100));
    for (i, h) in hits.iter().enumerate() {
        let from = if h.origin == crate::schema::ORIGIN_DOCUMENTS {
            " (user document)"
        } else if crate::hybrid::is_historical(h.pack.as_deref()) {
            HISTORICAL_MARK
        } else {
            ""
        };
        let text = truncate(&one_line(&h.text), SEARCH_TEXT_CHARS);
        // Only passage text counts for sources, not the title: a title shares words
        // with many answers it does not support.
        tracker.begin_view();
        tracker.record_shown(&h.article_id, h.passage, &text);
        out.push_str(&format!(
            "\n[{}] id: {} | passage: {} | {}{}\n{}\n",
            i + 1,
            h.article_id,
            h.passage,
            h.title,
            from,
            text
        ));
    }
    out.push_str("\nCall read_article with an id to read it before you answer.");
    ToolOutput::text(out)
}

fn read(library: &Library, tracker: &mut CitationTracker, args: &Args) -> ToolOutput {
    let (id, passage) = match id_and_passage(args) {
        Ok(v) => v,
        Err(e) => return ToolOutput::text(e),
    };
    let article = match library.read_article(&id) {
        Ok(Some(a)) => a,
        Ok(None) => return not_found(&id),
        Err(e) => return ToolOutput::text(format!("Error: could not read {id}: {e}")),
    };
    let n = article.passages.len();
    if n == 0 {
        return ToolOutput::text(format!("{} has no text.", article.title));
    }
    let center = passage.map(|p| (p as usize).min(n - 1));
    let (start, end) = window(&article.passages, center.unwrap_or(0), READ_BUDGET_CHARS);
    tracker.record_open(&article.id, center.map(|c| c as u32));

    let mut out = format!("Article: {} (id: {})\n", article.title, article.id);
    if let Some(url) = &article.source_url {
        out.push_str(&format!("Source: {url}\n"));
    }
    if crate::hybrid::is_historical(article.pack.as_deref()) {
        out.push_str(HISTORICAL_NOTE);
    }
    if start > 0 || end < n {
        out.push_str(&format!(
            "Showing passages {} to {} of {}. Call read_article with a passage number to read other parts.\n",
            start,
            end - 1,
            n
        ));
    }
    tracker.begin_view();
    for p in &article.passages[start..end] {
        let text = truncate(&p.text, READ_BUDGET_CHARS);
        tracker.record_shown(&article.id, p.index, &text);
        out.push_str(&format!("\n[passage {}]\n{}\n", p.index, text));
    }
    ToolOutput::text(out)
}

fn show(library: &Library, tracker: &mut CitationTracker, args: &Args) -> ToolOutput {
    let (id, passage) = match id_and_passage(args) {
        Ok(v) => v,
        Err(e) => return ToolOutput::text(e),
    };
    let info = match library.article_info(&id) {
        Ok(Some(i)) => i,
        Ok(None) => return not_found(&id),
        Err(e) => return ToolOutput::text(format!("Error: could not open {id}: {e}")),
    };
    let passage = passage.filter(|p| *p < info.passage_count);
    tracker.record_open(&info.id, passage);
    ToolOutput {
        content: format!("Showing \"{}\" to the user.", info.title),
        show: Some((info.id, passage)),
    }
}

fn not_found(id: &str) -> ToolOutput {
    ToolOutput::text(format!(
        "Error: no article with id \"{}\". Use an id from search_library results.",
        truncate(id, 100)
    ))
}

/// The widest run of passages around `center` that fits `budget` characters
/// (always at least the center passage). Returns `start..end`.
fn window(passages: &[crate::Passage], center: usize, budget: usize) -> (usize, usize) {
    let len = |i: usize| passages[i].text.chars().count();
    let (mut start, mut end) = (center, center + 1);
    let mut used = len(center);
    loop {
        let mut grew = false;
        if end < passages.len() && used + len(end) <= budget {
            used += len(end);
            end += 1;
            grew = true;
        }
        if start > 0 && used + len(start - 1) <= budget {
            used += len(start - 1);
            start -= 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    (start, end)
}

// ---- lenient argument parsing ----

type Args = Map<String, Value>;

/// Parse whatever the model sent: a JSON object, a JSON string holding an object
/// (double-encoded), an object inside code fences or surrounding text, or bare text
/// (kept under the key `_text`).
pub(crate) fn parse_arguments(raw: &str) -> Args {
    let raw = raw.trim();
    let mut value = serde_json::from_str::<Value>(raw).ok();
    if let Some(Value::String(inner)) = &value {
        value = serde_json::from_str::<Value>(inner.trim())
            .ok()
            .or_else(|| Some(Value::String(inner.clone())));
    }
    if value.is_none()
        && let (Some(a), Some(b)) = (raw.find('{'), raw.rfind('}'))
        && a < b
    {
        let inner = &raw[a..=b];
        value = serde_json::from_str::<Value>(inner)
            .ok()
            .or_else(|| serde_json::from_str::<Value>(&inner.replace('\'', "\"")).ok());
    }
    match value {
        Some(Value::Object(m)) => {
            // Some models wrap arguments: {"arguments": {...}} or {"parameters": {...}}.
            for k in ["arguments", "parameters", "args", "input"] {
                if m.len() == 1
                    && let Some(Value::Object(inner)) = m.get(k)
                {
                    return inner.clone();
                }
            }
            m
        }
        Some(Value::String(s)) => text_args(&s),
        Some(Value::Number(n)) => text_args(&n.to_string()),
        Some(Value::Array(a)) => match a.into_iter().next() {
            Some(Value::Object(m)) => m,
            Some(Value::String(s)) => text_args(&s),
            _ => Args::new(),
        },
        _ => text_args(raw.trim_matches('`')),
    }
}

fn text_args(s: &str) -> Args {
    let mut m = Args::new();
    if !s.trim().is_empty() {
        m.insert("_text".into(), Value::String(s.trim().to_string()));
    }
    m
}

fn normalize_name(name: &str) -> String {
    let n = name
        .trim()
        .trim_start_matches("functions.")
        .to_ascii_lowercase();
    match n.as_str() {
        "search" | "searchlibrary" | "library_search" | "search_documents" => SEARCH_LIBRARY.into(),
        "read" | "readarticle" | "open_article" | "get_article" => READ_ARTICLE.into(),
        "show" | "showarticle" | "display_article" => SHOW_ARTICLE.into(),
        "nolibrarymatch" | "no_match" | "no_results" => NO_LIBRARY_MATCH.into(),
        _ => n,
    }
}

fn string_arg(args: &Args, keys: &[&str]) -> Option<String> {
    let from = |v: &Value| match v {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Array(a) => Some(
            a.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    };
    keys.iter()
        .filter_map(|k| args.get(*k))
        .chain(args.get("_text"))
        .filter_map(from)
        .find(|s| !s.is_empty())
        .or_else(|| {
            // A single unknown key holding a string.
            if args.len() == 1 {
                args.values()
                    .next()
                    .and_then(from)
                    .filter(|s| !s.is_empty())
            } else {
                None
            }
        })
}

fn passage_arg(args: &Args) -> Option<u32> {
    PASSAGE_KEYS
        .iter()
        .filter_map(|k| args.get(*k))
        .find_map(|v| match v {
            Value::Number(n) => n
                .as_u64()
                .or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
                .map(|n| n.min(u32::MAX as u64) as u32),
            Value::String(s) => s
                .trim()
                .trim_start_matches(['#', 'p', 'P'])
                .parse::<u32>()
                .ok(),
            _ => None,
        })
}

/// Article id and optional passage. Accepts `prep://library/<id>#<p>` and `<id>#<p>`.
fn id_and_passage(args: &Args) -> Result<(String, Option<u32>), String> {
    let Some(raw) = string_arg(args, ID_KEYS) else {
        return Err(
            "Error: this tool needs an article id, for example {\"id\": \"ready-gov-water\"}."
                .into(),
        );
    };
    let mut id = raw.trim().trim_matches(['"', '\'', '`']).to_string();
    if let Some(rest) = id.strip_prefix("prep://library/") {
        id = rest.to_string();
    }
    let mut passage = passage_arg(args);
    if let Some((a, b)) = id.split_once('#') {
        if passage.is_none() {
            passage = b.trim().parse().ok();
        }
        id = a.to_string();
    }
    let id = id.trim().to_ascii_lowercase();
    if id.is_empty() {
        return Err(
            "Error: the article id is empty. Use an id from search_library results.".into(),
        );
    }
    Ok((id, passage))
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cut to at most `max` characters at a word boundary, adding "…" when cut.
pub(crate) fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    let cut = match cut.rfind(char::is_whitespace) {
        Some(i) if i > max / 2 => cut[..i].to_string(),
        _ => cut,
    };
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(raw: &str) -> Option<String> {
        string_arg(&parse_arguments(raw), QUERY_KEYS)
    }

    #[test]
    fn parses_odd_argument_shapes() {
        assert_eq!(
            q(r#"{"query": "boil water"}"#).as_deref(),
            Some("boil water")
        );
        assert_eq!(
            q(r#""{\"query\": \"boil water\"}""#).as_deref(),
            Some("boil water")
        );
        assert_eq!(
            q("```json\n{\"query\": \"boil\"}\n```").as_deref(),
            Some("boil")
        );
        assert_eq!(q("{'query': 'bleach'}").as_deref(), Some("bleach"));
        assert_eq!(q("boil water").as_deref(), Some("boil water"));
        assert_eq!(q(r#"{"q": "kit"}"#).as_deref(), Some("kit"));
        assert_eq!(
            q(r#"{"arguments": {"query": "kit"}}"#).as_deref(),
            Some("kit")
        );
        assert_eq!(
            q(r#"{"query": ["boil", "water"]}"#).as_deref(),
            Some("boil water")
        );
        assert_eq!(q(r#"{"whatever": "food"}"#).as_deref(), Some("food"));
        assert_eq!(q(""), None);
        assert_eq!(q("{}"), None);
    }

    #[test]
    fn parses_ids_and_passages() {
        let p = |raw: &str| id_and_passage(&parse_arguments(raw));
        assert_eq!(
            p(r#"{"id": "ready-gov-water", "passage": 2}"#),
            Ok(("ready-gov-water".into(), Some(2)))
        );
        assert_eq!(
            p(r#"{"id": "ready-gov-water", "passage": "3"}"#),
            Ok(("ready-gov-water".into(), Some(3)))
        );
        assert_eq!(
            p(r#"{"article_id": "X", "passage": 1.0}"#),
            Ok(("x".into(), Some(1)))
        );
        assert_eq!(
            p(r#"{"id": "prep://library/abc#4"}"#),
            Ok(("abc".into(), Some(4)))
        );
        assert_eq!(p("abc"), Ok(("abc".into(), None)));
        assert!(p("{}").is_err());
    }

    #[test]
    fn names_are_normalized() {
        assert_eq!(normalize_name("functions.search_library"), SEARCH_LIBRARY);
        assert_eq!(normalize_name(" Read_Article "), READ_ARTICLE);
    }

    #[test]
    fn truncates_at_words() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("one two three four", 10), "one two…");
    }

    #[test]
    fn definitions_have_four_tools() {
        let d = definitions();
        let names: Vec<_> = d
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            vec![SEARCH_LIBRARY, READ_ARTICLE, SHOW_ARTICLE, NO_LIBRARY_MATCH]
        );
    }
}
