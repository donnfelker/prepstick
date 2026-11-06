//! Sources are built from what the model actually saw (articles it opened, passages
//! search showed it), never from what it claims, and only when the answer's wording
//! matches the article. See [`CitationTracker::grounded_sources`].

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
///
/// Opens are kept in order and de-duplicated. An open of a specific passage
/// replaces an earlier open of the same article with no passage, and an open with
/// no passage is dropped when that article was already opened at a passage.
#[derive(Debug, Default, Clone)]
pub struct CitationTracker {
    opened: Vec<(String, Option<u32>)>,
    /// Passages `search_library` showed the model, in order, first hit per article.
    seen: Vec<(String, u32)>,
    /// The model called `no_library_match`: it answered from training data.
    general: bool,
}

impl CitationTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_open(&mut self, article_id: &str, passage: Option<u32>) {
        let id = article_id.trim();
        if id.is_empty() {
            return;
        }
        match passage {
            None => {
                if self.opened.iter().any(|(a, _)| a == id) {
                    return;
                }
                self.opened.push((id.to_string(), None));
            }
            Some(p) => {
                if self.opened.iter().any(|(a, q)| a == id && *q == Some(p)) {
                    return;
                }
                if let Some(slot) = self.opened.iter_mut().find(|(a, q)| a == id && q.is_none()) {
                    slot.1 = Some(p);
                    return;
                }
                self.opened.push((id.to_string(), Some(p)));
            }
        }
    }

    /// Record a passage that `search_library` showed the model.
    pub fn record_seen(&mut self, article_id: &str, passage: u32) {
        if !self.seen.iter().any(|(a, _)| a == article_id) {
            self.seen.push((article_id.to_string(), passage));
        }
    }

    /// Opened (article id, passage) pairs, in the order they were first opened.
    pub fn opened(&self) -> &[(String, Option<u32>)] {
        &self.opened
    }

    pub fn is_empty(&self) -> bool {
        self.opened.is_empty()
    }

    /// Record that the library had nothing relevant and the answer comes from
    /// the model's training data.
    pub fn mark_general(&mut self) {
        self.general = true;
    }

    pub fn is_general(&self) -> bool {
        self.general
    }

    /// Resolve every opened article. Articles that no longer exist (a removed user
    /// document) are skipped.
    ///
    /// A general answer (see [`CitationTracker::mark_general`]) has no sources: the
    /// articles it opened did not answer the question, and listing them would read as
    /// support. The UI shows its general-answer warning for answers with no sources.
    pub fn build_sources(&self, library: &Library) -> anyhow::Result<Vec<Source>> {
        if self.general {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for (id, passage) in &self.opened {
            if let Some(src) = source_for(library, id, *passage)? {
                out.push(src);
            }
        }
        Ok(out)
    }

    /// Sources for a finished answer: articles the model opened or that search showed
    /// it, kept only when the answer's wording matches the article
    /// ([`answer_overlap`] of at least [`GROUNDING_MIN`]).
    ///
    /// This does not trust the model's account of itself. A small model may open an
    /// unrelated article and then answer from training data, or answer from search
    /// snippets without opening anything. An answer with no grounded sources is a
    /// general answer, and the UI shows its warning.
    pub fn grounded_sources(&self, library: &Library, answer: &str) -> anyhow::Result<Vec<Source>> {
        if self.general || answer.trim().is_empty() {
            return Ok(Vec::new());
        }
        let mut candidates: Vec<(String, Option<u32>)> = self.opened.clone();
        for (id, p) in &self.seen {
            if !candidates.iter().any(|(a, _)| a == id) {
                candidates.push((id.clone(), Some(*p)));
            }
        }
        let mut out = Vec::new();
        for (id, passage) in candidates {
            let Some(article) = library.read_article(&id)? else {
                continue;
            };
            let text: String = article
                .passages
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if answer_overlap(answer, &text) < GROUNDING_MIN {
                continue;
            }
            if let Some(src) = source_for(library, &id, passage)? {
                out.push(src);
            }
        }
        Ok(out)
    }
}

/// Share of the answer's content words an article must contain to count as a source.
/// Measured on 50 Qwen3.5 4B answers against the seed pack: answers built from an
/// article scored 0.52 to 0.92, general answers 0.47 or less. The margin is thin;
/// re-measure when the real library packs land.
pub const GROUNDING_MIN: f64 = 0.5;

/// Share (0.0 to 1.0) of the answer's content words (4+ letters, trailing "s"
/// dropped, not stopwords or framing words like "according") that also appear in `text`.
pub fn answer_overlap(answer: &str, text: &str) -> f64 {
    let a = content_words(answer);
    if a.is_empty() {
        return 0.0;
    }
    let t = content_words(text);
    a.intersection(&t).count() as f64 / a.len() as f64
}

fn content_words(s: &str) -> std::collections::HashSet<String> {
    const STOP: &[&str] = &[
        "that",
        "this",
        "with",
        "from",
        "have",
        "will",
        "your",
        "they",
        "them",
        "their",
        "there",
        "what",
        "when",
        "where",
        "which",
        "while",
        "would",
        "could",
        "should",
        "about",
        "into",
        "than",
        "then",
        "also",
        "more",
        "most",
        "some",
        "such",
        "only",
        "other",
        "these",
        "those",
        "been",
        "being",
        "were",
        "very",
        "just",
        "like",
        "make",
        "made",
        "does",
        "done",
        "each",
        "over",
        "under",
        "after",
        "before",
        "because",
        "however",
        "through",
        "within",
        "without",
        "using",
        "used",
        "here",
        // Framing words that say where an answer came from, not what it says.
        "according",
        "library",
        "article",
        "information",
        "based",
        "general",
        "knowledge",
        "generally",
        "usually",
        "typically",
        "important",
        "ensure",
        "regularly",
        "recommended",
        "recommend",
        "guideline",
        "sure",
        "following",
        "step",
    ];
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4)
        .map(|w| match w.strip_suffix('s') {
            Some(stem) if stem.chars().count() >= 4 => stem,
            _ => w,
        })
        .filter(|w| !STOP.contains(w))
        .map(str::to_string)
        .collect()
}

fn source_for(library: &Library, id: &str, passage: Option<u32>) -> anyhow::Result<Option<Source>> {
    let Some(info) = library.article_info(id)? else {
        return Ok(None);
    };
    let passage = passage.filter(|p| *p < info.passage_count.max(1));
    Ok(Some(Source {
        article_id: info.id.clone(),
        passage,
        title: info.title,
        local_link: local_link(&info.id, passage),
        source_url: info.source_url,
        license: info.license,
        credit: info.credit,
    }))
}

/// `prep://library/<id>#<passage>`, or `prep://library/<id>` with no passage.
pub fn local_link(article_id: &str, passage: Option<u32>) -> String {
    match passage {
        Some(p) => format!("prep://library/{article_id}#{p}"),
        None => format!("prep://library/{article_id}"),
    }
}

/// True when `sentence` only says the library had nothing, like "The library doesn't
/// cover this." The server hides such an opening sentence: the UI's general-answer
/// warning already says it. A sentence that goes on to answer ("...but FEMA says")
/// is not a decline and is kept.
pub fn is_library_decline(sentence: &str) -> bool {
    let s = normalize(sentence);
    s.chars().count() <= 240
        && mentions_library_gap(&s)
        // "...but FEMA says three days" goes on to answer; "...but not on knots" and
        // "...but it does not explain knots" do not.
        && s.split_once(" but ").is_none_or(|(_, after)| {
            after.starts_with("not ") || NEGATIONS.iter().any(|n| after.contains(n))
        })
        && !s.contains("however")
}

fn normalize(s: &str) -> String {
    s.to_lowercase().replace(['\u{2019}', '\u{2018}'], "'")
}

/// `s` is lowercase. It names the library (or its articles) and says it lacks something.
fn mentions_library_gap(s: &str) -> bool {
    const SUBJECTS: &[&str] = &["library", "article", "document", "source"];
    SUBJECTS.iter().any(|w| s.contains(w)) && NEGATIONS.iter().any(|n| s.contains(n))
}

const NEGATIONS: &[&str] = &[
    "doesn't",
    "does not",
    "don't have",
    "do not have",
    "didn't",
    "did not",
    "couldn't find",
    "could not find",
    "can't find",
    "cannot find",
    "no information",
    "not contain",
    "not cover",
    "nothing",
    "no specific",
    "no article",
    "isn't",
    "is not",
    "aren't",
    "are not",
    "but not",
];

/// Remove the model's own "Sources:" section from an answer.
///
/// Recognizes a trailing section whose heading is "Sources", "Source", "References",
/// "Citations", "Bibliography", or "Works cited", written as `Sources:`,
/// `**Sources**`, `**Sources:**`, `## Sources`, `Sources: a, b` (one line), and so
/// on, optionally after a `---` rule. The section is removed only when it is the
/// end of the answer and every line in it looks like a list entry (bullets,
/// numbers, `[1]`, links) or a short line. Everything before it is left untouched
/// apart from trailing whitespace.
pub fn strip_model_sources(answer: &str) -> String {
    match find_model_sources(answer) {
        Some(at) => answer[..at].trim_end().to_string(),
        None => answer.to_string(),
    }
}

/// Byte offset where a trailing model-written sources section starts, if any.
/// Useful for streaming: text from this offset on should not be shown.
pub fn find_model_sources(answer: &str) -> Option<usize> {
    // Byte offsets of line starts.
    let mut starts = vec![0usize];
    for (i, b) in answer.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    let line_at = |i: usize| -> &str {
        let s = starts[i];
        let e = starts.get(i + 1).map(|e| e - 1).unwrap_or(answer.len());
        answer[s..e].trim_end_matches('\r')
    };
    let n = starts.len();
    // Scan from the bottom for the last heading line.
    for i in (0..n).rev() {
        let line = line_at(i);
        let Some(rest_inline) = heading_rest(line) else {
            continue;
        };
        // Every later line must look like a sources entry.
        let tail_ok = (i + 1..n).all(|j| looks_like_entry(line_at(j)));
        let tail_lines = (i + 1..n)
            .filter(|j| !line_at(*j).trim().is_empty())
            .count();
        if !tail_ok || tail_lines > 30 {
            return None;
        }
        if tail_lines == 0 && rest_inline.is_empty() && i == 0 {
            // A lone "Sources" word as the whole answer: leave it.
            return None;
        }
        // Also take a horizontal rule and blank lines just above the heading.
        let mut start = i;
        while start > 0 {
            let prev = line_at(start - 1).trim();
            if prev.is_empty() || is_rule(prev) {
                start -= 1;
            } else {
                break;
            }
        }
        return Some(starts[start]);
    }
    None
}

const HEADINGS: &[&str] = &[
    "sources",
    "source",
    "sources used",
    "references",
    "reference",
    "citations",
    "bibliography",
    "works cited",
    "source(s)",
];

const LEAD_WORDS: &[&str] = &[
    "your", "my", "our", "the", "here", "are", "main", "key", "cited",
];

/// If `line` is a sources heading, return whatever follows it on the same line.
fn heading_rest(line: &str) -> Option<&str> {
    let mut t = line.trim();
    t = t.trim_start_matches('#').trim_start();
    // Strip a leading emphasis marker run.
    let mut t_noemph = t.trim_start_matches(['*', '_']);
    // Allow short lead words: "Your sources:", "Here are the references:".
    // Keep in step with the server's streaming filter (`answer_filter.rs`).
    'lead: for _ in 0..3 {
        for w in LEAD_WORDS {
            if let Some(head) = t_noemph.get(..w.len())
                && head.eq_ignore_ascii_case(w)
                && t_noemph[w.len()..].starts_with(' ')
            {
                t_noemph = t_noemph[w.len()..].trim_start();
                continue 'lead;
            }
        }
        break;
    }
    let lower = t_noemph.to_lowercase();
    for h in HEADINGS {
        if !lower.starts_with(h) {
            continue;
        }
        let after = &t_noemph[h.len()..];
        // Accept: end, ':' , emphasis then ':' or end.
        let after_emph = after.trim_start_matches(['*', '_']);
        let (colon, rest) = match after_emph.strip_prefix(':') {
            Some(r) => (true, r.trim_start_matches(['*', '_'])),
            None => (false, after_emph),
        };
        let rest = rest.trim();
        if rest.is_empty() {
            return Some(rest);
        }
        // "Sources: [1] Water, Ready.gov" on one line.
        if colon {
            return Some(rest);
        }
    }
    None
}

fn is_rule(t: &str) -> bool {
    t.len() >= 3
        && (t.chars().all(|c| c == '-')
            || t.chars().all(|c| c == '*')
            || t.chars().all(|c| c == '_'))
}

fn looks_like_entry(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return true;
    }
    if t.chars().count() > 300 {
        return false;
    }
    if t.starts_with(['-', '*', '+', '•', '[', '<']) {
        return true;
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && t[digits..].starts_with(['.', ')', ':']) {
        return true;
    }
    if t.contains("://") || t.contains("prep://") {
        return true;
    }
    // A short line such as a bare title.
    t.chars().count() <= 120
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "Boil water for one full minute.\n\nLet it cool before drinking.";

    #[test]
    fn strips_common_shapes() {
        let tails = [
            "\n\nSources:\n- Water, Ready.gov\n- EPA",
            "\n\n**Sources**\n1. Water\n2. EPA",
            "\n\n**Sources:**\n* [Water](prep://library/ready-gov-water#2)",
            "\n\n## Sources\n\n- https://www.ready.gov/water",
            "\n\n### References\n[1] Ready.gov Water",
            "\n\nReferences:\n\n1) EPA, Emergency Disinfection",
            "\n\nSources: Ready.gov Water; EPA",
            "\n\n---\n\nSources:\n- Ready.gov",
            "\n\n__Citations__\n- one",
            "\n\nSources:",
            "\n\nsources:\n• Water\n",
        ];
        for tail in tails {
            let answer = format!("{BODY}{tail}");
            assert_eq!(strip_model_sources(&answer), BODY, "tail: {tail:?}");
        }
    }

    #[test]
    fn leaves_answers_without_sources_alone() {
        assert_eq!(strip_model_sources(BODY), BODY);
        let s = "Use the sources of clean water you have.\nSources of power matter too.";
        assert_eq!(strip_model_sources(s), s);
    }

    #[test]
    fn keeps_a_sources_heading_followed_by_prose() {
        let long = "x ".repeat(200);
        let s = format!("Intro.\n\nSources:\n{long}");
        assert_eq!(strip_model_sources(&s), s);
    }

    #[test]
    fn only_a_trailing_section_is_removed() {
        let s = "Sources:\n- a\n\nThen more answer text that is a real paragraph and keeps going, long enough to be prose rather than an entry in a list of sources, because it continues past the length a bare title would have.";
        assert_eq!(strip_model_sources(s), s);
    }

    #[test]
    fn find_offset_matches_strip() {
        let s = format!("{BODY}\n\nSources:\n- x");
        let at = find_model_sources(&s).unwrap();
        assert_eq!(s[..at].trim_end(), BODY);
    }

    #[test]
    fn tracker_dedupes_in_order() {
        let mut t = CitationTracker::new();
        t.record_open("b", Some(1));
        t.record_open("a", None);
        t.record_open("b", Some(1));
        t.record_open("a", Some(3)); // upgrades the passage-less open in place
        t.record_open("a", None); // already opened at a passage
        t.record_open("b", Some(2));
        t.record_open("  ", None);
        assert_eq!(
            t.opened(),
            &[
                ("b".to_string(), Some(1)),
                ("a".to_string(), Some(3)),
                ("b".to_string(), Some(2))
            ]
        );
    }

    #[test]
    fn local_links() {
        assert_eq!(local_link("x", Some(4)), "prep://library/x#4");
        assert_eq!(local_link("x", None), "prep://library/x");
    }

    #[test]
    fn strips_headings_with_lead_words() {
        for heading in [
            "Your sources:",
            "**Your sources:**",
            "Here are the sources:",
            "## The references",
        ] {
            let answer =
                format!("Boil water for one minute.\n\n{heading}\n- Ready.gov water page\n");
            assert_eq!(
                strip_model_sources(&answer),
                "Boil water for one minute.",
                "{heading}"
            );
        }
        // A sentence that starts with a lead word is not a heading.
        let keep = "Your source of water matters.\nUse stored water first.";
        assert_eq!(strip_model_sources(keep), keep);
    }

    #[test]
    fn library_decline_sentences() {
        assert!(is_library_decline("The library doesn't cover this."));
        assert!(is_library_decline("The library has nothing on this."));
        assert!(is_library_decline(
            "I couldn\u{2019}t find anything about sourdough in the library."
        ));
        assert!(!is_library_decline(
            "The library doesn't say exactly, but FEMA recommends three days."
        ));
        assert!(!is_library_decline(
            "Store one gallon of water per person per day."
        ));
    }

    #[test]
    fn overlap_separates_grounded_and_general_answers() {
        let article = "Store at least one gallon of water per person per day for several days, \
                       for drinking and sanitation. Children and nursing mothers may need more.";
        assert!(
            answer_overlap(
                "Store one gallon of water per person per day for drinking and sanitation.",
                article
            ) >= GROUNDING_MIN
        );
        assert!(answer_overlap("The capital of Australia is Canberra.", article) < GROUNDING_MIN);
        assert!(
            answer_overlap(
                "Make a loop, pass the working end around the standing part.",
                article
            ) < GROUNDING_MIN
        );
        assert_eq!(answer_overlap("", article), 0.0);
    }
}
