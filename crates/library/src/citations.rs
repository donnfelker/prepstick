//! Sources are built from what the model actually saw (passages search showed it and
//! passages `read_article` returned, with their text as shown), never from what it
//! claims, and only when the answer's wording matches one of those passages. Answer
//! words are weighted by how rare they are in the index, so common words ("water",
//! "Australia") cannot carry a match on their own. See [`CitationTracker::grounding`].

use std::collections::{HashMap, HashSet};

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
    /// `/library/original/<id>?p=<passage>` when the article's source PDF is on the
    /// stick: the app server redirects it to that PDF at the passage's page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_url: Option<String>,
    /// The article is from a historical book pack ([`crate::hybrid::HISTORICAL_PACKS`]):
    /// the UI labels the source "historical book". Sent only when true.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub historical: bool,
}

/// One passage the model was shown, with the text exactly as the tool returned it.
#[derive(Debug, Clone, PartialEq)]
pub struct ShownPassage {
    pub article_id: String,
    pub passage: u32,
    pub text: String,
    /// Which tool result showed it: every search hit and every `read_article` call
    /// gets its own number, in order.
    pub view: usize,
}

/// How well an answer matches the best text the model saw from one article.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Grounding {
    pub article_id: String,
    /// The best matching passage.
    pub passage: u32,
    /// Rarity-weighted share of the answer's content words found in the best text the
    /// model saw from this article (one search hit, or one `read_article` result),
    /// 0.0 to 1.0 (see [`weighted_overlap`]).
    pub score: f64,
    /// Shared words that are rare in the index (see [`DISTINCTIVE_MAX_SHARE`]).
    pub distinctive: usize,
}

impl Grounding {
    /// True when the answer counts as built from this article.
    pub fn is_source(&self) -> bool {
        self.score >= GROUNDING_MIN && self.distinctive >= DISTINCTIVE_MIN
    }
}

/// Records every tool call during one answer: articles opened (`read_article`,
/// `show_article`) and every passage whose text the model was shown.
///
/// Opens are kept in order and de-duplicated. An open of a specific passage
/// replaces an earlier open of the same article with no passage, and an open with
/// no passage is dropped when that article was already opened at a passage.
#[derive(Debug, Default, Clone)]
pub struct CitationTracker {
    opened: Vec<(String, Option<u32>)>,
    /// Passages shown to the model (search hits and read_article text), in order.
    shown: Vec<ShownPassage>,
    views: usize,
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

    /// Start a new tool result. Passages recorded with [`CitationTracker::record_shown`]
    /// until the next call belong to it.
    pub fn begin_view(&mut self) {
        self.views += 1;
    }

    /// Record a passage whose `text` (as shown) a tool returned to the model.
    pub fn record_shown(&mut self, article_id: &str, passage: u32, text: &str) {
        let id = article_id.trim();
        if id.is_empty() || text.trim().is_empty() {
            return;
        }
        self.shown.push(ShownPassage {
            article_id: id.to_string(),
            passage,
            text: text.to_string(),
            view: self.views,
        });
    }

    /// Opened (article id, passage) pairs, in the order they were first opened.
    pub fn opened(&self) -> &[(String, Option<u32>)] {
        &self.opened
    }

    /// Every passage shown to the model, in order.
    pub fn shown(&self) -> &[ShownPassage] {
        &self.shown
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

    /// For each article the model was shown text from, how well `answer` matches its
    /// best shown text (one search hit or one `read_article` result). Articles come in
    /// the order the model first saw them. Empty
    /// for a general answer ([`CitationTracker::mark_general`]) or an empty answer.
    ///
    /// Only the text the model saw counts: an article it opened at passage 40 is
    /// scored against the passages `read_article` returned, not the whole article,
    /// and an article it never saw is never scored.
    pub fn grounding(&self, library: &Library, answer: &str) -> anyhow::Result<Vec<Grounding>> {
        if self.general || answer.trim().is_empty() || self.shown.is_empty() {
            return Ok(Vec::new());
        }
        let words = if self.showed_historical(library)? {
            content_words(&without_historical_notes(answer))
        } else {
            content_words(answer)
        };
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let weights = WordWeights::from_library(library, &words);
        Ok(best_passages(&self.shown, &words, &weights))
    }

    /// True when a passage the model was shown comes from a historical book pack
    /// ([`crate::hybrid::HISTORICAL_PACKS`]).
    fn showed_historical(&self, library: &Library) -> anyhow::Result<bool> {
        let mut seen = HashSet::new();
        for p in &self.shown {
            if !seen.insert(p.article_id.as_str()) {
                continue;
            }
            if let Some(info) = library.article_info(&p.article_id)?
                && crate::hybrid::is_historical(info.pack.as_deref())
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Sources for a finished answer: the articles whose [`Grounding`] passes
    /// [`Grounding::is_source`], each linked at its best passage.
    ///
    /// This does not trust the model's account of itself. A small model may open an
    /// unrelated article and then answer from training data, or answer from search
    /// snippets without opening anything. An answer with no grounded sources is a
    /// general answer, and the UI shows its warning.
    pub fn grounded_sources(&self, library: &Library, answer: &str) -> anyhow::Result<Vec<Source>> {
        let report = self.grounding(library, answer)?;
        sources_for(library, &report)
    }
}

/// A paragraph of at most this many words that mentions "historical" is a note and is
/// left out whole; in a longer one only the sentences that mention it are.
const HISTORICAL_NOTE_MAX_WORDS: usize = 40;

/// `answer` without the model's notes that a method is historical. The system prompt
/// asks the model to say when a method comes from a historical book
/// ([`crate::tools::HISTORICAL_RULE`]); that note is not in the book, so it is left
/// out of the match, or every answer built from a historical book would lose its
/// sources (and with them the "historical book" label). A short paragraph that
/// mentions "historical" is left out whole, and in a longer paragraph only the
/// sentences that do. The whole answer is used when nothing would be left.
/// [`CitationTracker::grounding`] applies this only when a historical book was shown.
pub fn without_historical_notes(answer: &str) -> String {
    let mentions = |t: &str| {
        t.split(|c: char| !c.is_alphanumeric())
            .any(|w| w.eq_ignore_ascii_case("historical") || w.eq_ignore_ascii_case("historically"))
    };
    let normalized = answer.replace("\r\n", "\n");
    let mut kept: Vec<String> = Vec::new();
    for p in normalized.split("\n\n") {
        if !mentions(p) {
            kept.push(p.to_string());
            continue;
        }
        if p.split_whitespace().count() <= HISTORICAL_NOTE_MAX_WORDS {
            continue;
        }
        let rest: Vec<&str> = sentences(p).into_iter().filter(|s| !mentions(s)).collect();
        kept.push(rest.join(" "));
    }
    if kept.iter().all(|p| p.trim().is_empty()) {
        answer.to_string()
    } else {
        kept.join("\n\n")
    }
}

/// The sentences of `p`, split after `.`, `!` or `?` and a space.
fn sentences(p: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let b = p.as_bytes();
    for i in 0..b.len() {
        if matches!(b[i], b'.' | b'!' | b'?')
            && b.get(i + 1).is_some_and(|c| c.is_ascii_whitespace())
        {
            out.push(p[start..=i].trim());
            start = i + 1;
        }
    }
    if start < p.len() && !p[start..].trim().is_empty() {
        out.push(p[start..].trim());
    }
    out
}

/// Resolve the articles in `report` that pass [`Grounding::is_source`]. Articles that
/// no longer exist (a removed user document) are skipped.
pub fn sources_for(library: &Library, report: &[Grounding]) -> anyhow::Result<Vec<Source>> {
    let mut out = Vec::new();
    for g in report.iter().filter(|g| g.is_source()) {
        if let Some(src) = source_for(library, &g.article_id, Some(g.passage))? {
            out.push(src);
        }
    }
    Ok(out)
}

/// Best tool result per article, in first-seen order. A tool result ("view") is one
/// search hit (up to [`crate::tools::SEARCH_TEXT_CHARS`] characters) or the passages
/// one `read_article` call returned (up to [`crate::tools::READ_BUDGET_CHARS`]), scored
/// as one text: an answer often draws on two or three passages of one read. The
/// reported passage is the view's passage that matches the answer best on its own.
fn best_passages(
    shown: &[ShownPassage],
    words: &HashSet<String>,
    weights: &WordWeights,
) -> Vec<Grounding> {
    let mut out: Vec<Grounding> = Vec::new();
    let mut i = 0;
    while i < shown.len() {
        let mut j = i + 1;
        while j < shown.len()
            && shown[j].view == shown[i].view
            && shown[j].article_id == shown[i].article_id
        {
            j += 1;
        }
        let view = &shown[i..j];
        let text = view
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let (score, distinctive) = weighted_overlap(words, &text, weights);
        let passage = view
            .iter()
            .map(|p| (weighted_overlap(words, &p.text, weights).0, p.passage))
            .fold((f64::MIN, view[0].passage), |best, x| {
                if x.0 > best.0 { x } else { best }
            })
            .1;
        let article_id = &view[0].article_id;
        match out.iter_mut().find(|g| &g.article_id == article_id) {
            Some(g) => {
                if (score, distinctive) > (g.score, g.distinctive) {
                    g.score = score;
                    g.distinctive = distinctive;
                    g.passage = passage;
                }
            }
            None => out.push(Grounding {
                article_id: article_id.clone(),
                passage,
                score,
                distinctive,
            }),
        }
        i = j;
    }
    out
}

/// Weighted share of the answer that the best text the model saw from an article must
/// cover for it to count as a source. Measured on Essentials with Qwen3.5 4B (56 live
/// answers) and 207 stored eval answers: answers not supported by what the model saw
/// scored up to 0.50, supported ones from 0.51, so there is no clean margin and the
/// threshold sits on the side that shows the general-answer warning. See
/// `docs/decisions/2026-11-05-grounded-sources-by-shown-passages.md`.
pub const GROUNDING_MIN: f64 = 0.55;

/// Rare shared words a source passage must have, besides the weighted share.
pub const DISTINCTIVE_MIN: usize = 3;

/// A word is "distinctive" when at most this share of the index's passages contain it
/// (0.5%: about 2,400 of the 474,000 Essentials passages).
pub const DISTINCTIVE_MAX_SHARE: f64 = 0.005;

/// Passage counts used to weight answer words by rarity (inverse document frequency).
#[derive(Debug, Clone, Default)]
pub struct WordWeights {
    total: u64,
    counts: HashMap<String, u64>,
}

impl WordWeights {
    /// Look the words up in the library's indexes. If that fails, every word weighs
    /// the same and none is distinctive, so nothing is cited on rare words alone.
    pub fn from_library(library: &Library, words: &HashSet<String>) -> Self {
        let list: Vec<String> = words.iter().cloned().collect();
        match library.word_frequencies(&list) {
            Ok((total, counts)) => Self {
                total,
                counts: list.into_iter().zip(counts).collect(),
            },
            Err(_) => Self::default(),
        }
    }

    /// From known counts (tests and offline measurement).
    pub fn new(total: u64, counts: HashMap<String, u64>) -> Self {
        Self { total, counts }
    }

    fn count(&self, word: &str) -> u64 {
        self.counts.get(word).copied().unwrap_or(0)
    }

    /// `ln((N + 1) / (n + 1))`: 0 for a word in every passage, highest for a word in
    /// none. With no counts every word weighs 1.
    pub fn weight(&self, word: &str) -> f64 {
        if self.total == 0 {
            return 1.0;
        }
        ((self.total as f64 + 1.0) / (self.count(word) as f64 + 1.0))
            .ln()
            .max(0.0)
    }

    pub fn is_distinctive(&self, word: &str) -> bool {
        if self.total == 0 {
            return false;
        }
        let limit = (self.total as f64 * DISTINCTIVE_MAX_SHARE).max(3.0);
        (self.count(word) as f64) <= limit
    }
}

/// Rarity-weighted share (0.0 to 1.0) of the answer's content words `words` that also
/// appear in `text`, and how many of the shared words are distinctive.
pub fn weighted_overlap(
    words: &HashSet<String>,
    text: &str,
    weights: &WordWeights,
) -> (f64, usize) {
    if words.is_empty() {
        return (0.0, 0);
    }
    let t = content_words(text);
    let (mut all, mut shared, mut distinctive) = (0.0, 0.0, 0usize);
    for w in words {
        let wt = weights.weight(w);
        all += wt;
        if t.contains(w) {
            shared += wt;
            if weights.is_distinctive(w) {
                distinctive += 1;
            }
        }
    }
    let score = if all > 0.0 { shared / all } else { 0.0 };
    (score, distinctive)
}

/// Unweighted share (0.0 to 1.0) of the answer's content words that also appear in
/// `text`.
pub fn answer_overlap(answer: &str, text: &str) -> f64 {
    let a = content_words(answer);
    weighted_overlap(&a, text, &WordWeights::default()).0
}

/// Content words of `s`: lowercase, 4+ letters or 2+ digits, a trailing "s" dropped,
/// not stopwords or framing words like "according".
pub fn content_words(s: &str) -> HashSet<String> {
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
        .filter(|w| {
            let n = w.chars().count();
            n >= 4 || (n >= 2 && w.chars().all(|c| c.is_ascii_digit()))
        })
        .map(|w| match w.strip_suffix('s') {
            Some(stem) if stem.chars().count() >= 4 => stem,
            _ => w,
        })
        .filter(|w| !STOP.contains(w))
        .map(str::to_string)
        .collect()
}

/// The source line for one passage of an article, as an answer would cite it. `None` when
/// the article is not in this library.
pub fn source_for(
    library: &Library,
    id: &str,
    passage: Option<u32>,
) -> anyhow::Result<Option<Source>> {
    let Some(info) = library.article_info(id)? else {
        return Ok(None);
    };
    let passage = passage.filter(|p| *p < info.passage_count.max(1));
    let original_url = library
        .original(&info.id)?
        .filter(|o| o.kind == "pdf")
        .map(|_| original_link(&info.id, passage));
    Ok(Some(Source {
        article_id: info.id.clone(),
        passage,
        title: info.title,
        local_link: local_link(&info.id, passage),
        source_url: info.source_url,
        license: info.license,
        credit: info.credit,
        original_url,
        historical: crate::hybrid::is_historical(info.pack.as_deref()),
    }))
}

/// `/library/original/<id>?p=<passage>`: the app server route that opens the
/// article's source PDF at the page where the passage starts.
pub fn original_link(article_id: &str, passage: Option<u32>) -> String {
    match passage {
        Some(p) => format!("/library/original/{article_id}?p={p}"),
        None => format!("/library/original/{article_id}"),
    }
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
/// warning already says it.
///
/// The match is anchored: the sentence must open with the library (or the articles,
/// the search, "I couldn't find", "There is no") and say it lacks something within a
/// few words of that opening. A sentence that goes on to answer ("...but FEMA says",
/// "..., it says one minute") is not a decline. Content that only mentions the library
/// or a negation somewhere ("The FEMA document says water does not go bad") is kept.
pub fn is_library_decline(sentence: &str) -> bool {
    let s = normalize(sentence);
    if s.chars().count() > 240 || s.contains("however") {
        return false;
    }
    let s = strip_preamble(&s);
    if !tails_are_negative(s) {
        return false;
    }
    if NONE_OPENERS.iter().any(|o| s.starts_with(o)) {
        return true;
    }
    if I_THERE_OPENERS.iter().any(|o| s.starts_with(o)) {
        return names_library(s);
    }
    if let Some(rest) = after_subject(s) {
        let first = rest.split_whitespace().next().unwrap_or("");
        return gap_near_start(rest) || (COVER_VERBS.contains(&first) && s.contains(" but "));
    }
    false
}

/// True when `prefix`, the start of a sentence still being written, could still turn
/// into a library decline. Used to stream an answer's opening as soon as it cannot.
pub fn could_be_library_decline(prefix: &str) -> bool {
    let mut s = normalize(prefix);
    // Keep a trailing space: "the library" and "the libraryx" differ.
    if prefix.ends_with(char::is_whitespace) && !s.is_empty() {
        s.push(' ');
    }
    let s = s.as_str();
    if PREAMBLES.iter().any(|p| p.starts_with(s)) {
        return true;
    }
    let s = strip_preamble(s);
    opener_list().any(|o| {
        o.starts_with(s)
            || s.strip_prefix(o).is_some_and(|rest| {
                o.ends_with(' ') || rest.is_empty() || rest.starts_with([' ', '\''])
            })
    })
}

fn opener_list() -> impl Iterator<Item = &'static str> {
    LIBRARY_SUBJECTS
        .iter()
        .chain(I_THERE_OPENERS)
        .chain(NONE_OPENERS)
        .copied()
}

/// Lowercase, straight apostrophes, single spaces, trimmed.
fn normalize(s: &str) -> String {
    s.to_lowercase()
        .replace(['\u{2019}', '\u{2018}'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const PREAMBLES: &[&str] = &[
    "unfortunately, ",
    "sorry, ",
    "i'm sorry, ",
    "i am sorry, ",
    "it looks like ",
    "it seems that ",
    "it seems ",
    "it appears that ",
    "it appears ",
];

fn strip_preamble(s: &str) -> &str {
    let mut s = s;
    // "Unfortunately, it looks like..." can stack two.
    for _ in 0..2 {
        if let Some(rest) = PREAMBLES.iter().find_map(|p| s.strip_prefix(p)) {
            s = rest;
        }
    }
    s
}

/// Sentence openings naming the library or its results. Longest first.
const LIBRARY_SUBJECTS: &[&str] = &[
    "a search of the library",
    "i searched the library",
    "searching the library",
    "my library search",
    "the library search",
    "the offline library",
    "the search results",
    "those articles",
    "these articles",
    "your documents",
    "your library",
    "this library",
    "the articles",
    "the documents",
    "the passages",
    "the library",
    "the results",
    "the sources",
    "our library",
    "the search",
    "my library",
    "my search",
];

/// Openings that already state the gap; the sentence must also name the library.
const I_THERE_OPENERS: &[&str] = &[
    "i couldn't find",
    "i could not find",
    "i can't find",
    "i cannot find",
    "i didn't find",
    "i did not find",
    "i found no ",
    "i found nothing",
    "i wasn't able to find",
    "i was not able to find",
    "i don't have",
    "i do not have",
    "there is no ",
    "there's no ",
    "there are no ",
    "there isn't ",
    "there aren't ",
    "there is nothing",
    "there's nothing",
    "there was no ",
    "there were no ",
];

/// Openings that are a decline on their own.
const NONE_OPENERS: &[&str] = &[
    "nothing in the library",
    "nothing in your library",
    "no article ",
    "no articles ",
    "no documents ",
    "no library ",
    "none of the articles",
    "none of the library",
    "none of the documents",
];

/// "The library has/contains/covers X, but not Y."
const COVER_VERBS: &[&str] = &[
    "has", "have", "contains", "contain", "covers", "cover", "includes", "include", "mentions",
    "only", "focuses", "seems", "appears",
];

/// What follows the subject in a decline: the library lacks something.
const GAP_PHRASES: &[&str] = &[
    "has nothing",
    "have nothing",
    "has no ",
    "have no ",
    "contains no ",
    "contain no ",
    "contains nothing",
    "contain nothing",
    "returned no ",
    "returned nothing",
    "turned up nothing",
    "turned up no ",
    "found nothing",
    "found no ",
    "is silent",
    "are silent",
    "isn't covered",
    "is not covered",
    "aren't covered",
    "are not covered",
    "couldn't find",
    "could not find",
    "can't find",
    "cannot find",
    "wasn't able to find",
    "was not able to find",
    "lacks ",
    "lack ",
    "no information",
    "no specific",
    "nothing on ",
    "nothing about ",
    "isn't in ",
    "is not in ",
    "aren't in ",
    "are not in ",
];

const GAP_NEGATIONS: &[&str] = &[
    "doesn't ",
    "does not ",
    "don't ",
    "do not ",
    "didn't ",
    "did not ",
];
const GAP_VERBS: &[&str] = &[
    "cover",
    "have",
    "contain",
    "include",
    "mention",
    "discuss",
    "address",
    "say",
    "list",
    "explain",
    "describe",
    "seem to",
    "appear to",
    "go into",
    "give",
    "offer",
    "provide",
    "return",
    "show",
    "turn up",
    "find",
    "talk about",
];

/// Byte offset of the first gap phrase in `s` that starts on a word boundary.
fn first_gap(s: &str) -> Option<usize> {
    let at_word = |i: usize| i == 0 || s.as_bytes()[i - 1] == b' ';
    let mut best: Option<usize> = None;
    let mut consider = |i: usize| {
        if at_word(i) && best.is_none_or(|b| i < b) {
            best = Some(i);
        }
    };
    for g in GAP_PHRASES {
        for (i, _) in s.match_indices(g) {
            consider(i);
        }
    }
    for n in GAP_NEGATIONS {
        for (i, _) in s.match_indices(n) {
            let after = &s[i + n.len()..];
            if GAP_VERBS.iter().any(|v| after.starts_with(v)) {
                consider(i);
            }
        }
    }
    best
}

/// The gap comes within four words of the subject: "The library on the stick doesn't
/// cover this", not "The library's FEMA guide says stored water does not go bad".
fn gap_near_start(rest: &str) -> bool {
    first_gap(rest).is_some_and(|i| rest[..i].split_whitespace().count() <= 4)
}

/// What comes after a library subject (and its "'s"), if `s` opens with one.
fn after_subject(s: &str) -> Option<&str> {
    LIBRARY_SUBJECTS.iter().find_map(|subj| {
        let rest = s.strip_prefix(subj)?;
        let rest = rest.strip_prefix("'s").unwrap_or(rest);
        rest.strip_prefix(' ')
    })
}

fn names_library(s: &str) -> bool {
    [
        "library", "article", "document", "passage", "search", "source",
    ]
    .iter()
    .any(|w| s.contains(w))
}

/// Clauses after "but", "so", a semicolon, and the like must also be negative:
/// "...but not on knots" is a decline, "...but FEMA says three days" answers.
fn tails_are_negative(s: &str) -> bool {
    const SEPS: &[&str] = &[
        " but ",
        " so ",
        ";",
        " - ",
        ", and ",
        ", it ",
        ", they ",
        " although ",
        " though ",
        " instead",
        " which ",
    ];
    let mut cuts: Vec<usize> = SEPS
        .iter()
        .flat_map(|sep| s.match_indices(sep).map(move |(i, m)| i + m.len()))
        .collect();
    cuts.sort_unstable();
    cuts.iter().all(|&c| {
        let t = s[c..].trim_start_matches([' ', ',']);
        t.is_empty()
            || t.starts_with("not ")
            || t.starts_with("no ")
            || t.starts_with("nothing")
            || first_gap(t).is_some()
    })
}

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
mod historical_note_tests {
    use super::without_historical_notes;

    #[test]
    fn historical_notes_are_left_out_of_the_match() {
        let a = "Unlay the strands and tuck each one.\n\n*Note: This method comes from a historical book published in 1914. Modern rope work may differ.*";
        assert_eq!(
            without_historical_notes(a),
            "Unlay the strands and tuck each one."
        );
        let only = "Historically, people tucked the strands.";
        assert_eq!(without_historical_notes(only), only);
        let plain = "Boil water for one minute.\n\nLet it cool.";
        assert_eq!(without_historical_notes(plain), plain);
    }

    #[test]
    fn an_inline_note_drops_only_its_sentence() {
        let long = "Soak the hide in a barrel of lime water for a week, turning it every day so the hair loosens evenly. Then scrape it over a smooth log with a dull knife, working from the neck toward the tail. This method is historical and may be out of date. Rinse the hide in clean water and stretch it on a frame to dry in the shade.";
        let out = without_historical_notes(long);
        assert!(!out.contains("historical"), "{out}");
        assert!(out.contains("Soak the hide"));
        assert!(out.contains("stretch it on a frame"));
    }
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
        assert!(is_library_decline(
            "The library contains information about water treatment, but not on knots."
        ));
        assert!(is_library_decline(
            "The library doesn't have a guide on sourdough."
        ));
        assert!(is_library_decline(
            "Unfortunately, the offline library on the stick does not cover this topic."
        ));
        assert!(is_library_decline(
            "There is no information about sourdough in the library."
        ));
        assert!(is_library_decline(
            "I searched the library but found nothing on yeast."
        ));
        assert!(is_library_decline(
            "The articles I found don't mention sourdough."
        ));
    }

    /// Real content must never count as a decline, even when it names the library or
    /// has a negation in it.
    #[test]
    fn content_sentences_are_not_declines() {
        for s in [
            "The FEMA document says stored water does not go bad if the seal is intact.",
            "The library's FEMA guide says stored water does not go bad if sealed.",
            "The library recommends not drinking untreated water.",
            "The articles recommend boiling for one minute; they do not mention altitude.",
            "Commercially bottled water does not need rotating until its expiration date.",
            "The library doesn't say how long, so plan on six months.",
            "The library doesn't cover sourdough, it says to store flour cool and dry.",
            "Source water from a spring that is not near a road.",
            "I don't have to tell you that wet matches do not light.",
            "There is no need to boil water that came sealed from the store.",
            "The Red Cross articles in the library are not hard to follow: store water first.",
        ] {
            assert!(!is_library_decline(s), "dropped content: {s}");
        }
    }

    #[test]
    fn decline_prefixes() {
        for p in [
            "",
            "T",
            "The",
            "The ",
            "The lib",
            "The library",
            "Unfortun",
            "Unfortunately, the",
            "I couldn",
            "There is no",
        ] {
            assert!(could_be_library_decline(p), "should hold {p:?}");
        }
        for p in [
            "Store",
            "The water",
            "Boil ",
            "I recommend",
            "There are three",
            "The libraryx",
            "Unfortunately, boil",
        ] {
            assert!(!could_be_library_decline(p), "should stream {p:?}");
        }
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
