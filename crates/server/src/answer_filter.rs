//! Streams answer text to the UI while holding back anything that could be the start
//! of a model-written "Sources:" section. Once such a line appears, the rest of the
//! answer is dropped: the server builds the real sources itself.
//!
//! A sources heading is a short line (at most [`MAX_HEADING_WORDS`] words before any
//! colon) made only of [`HEADER_WORDS`] and [`LEAD_WORDS`], with at least one header
//! word: "Sources:", "**Your sources:**", "## References", "Sources used:".
//!
//! It also holds back the answer's opening. Sentences there that only say the library
//! had nothing ("The library doesn't cover this.", "It only covers kits.") are dropped,
//! and a leading "Based on general knowledge," is trimmed: the UI's general-answer
//! warning already says both.

use prepstick_library::citations::is_library_decline;

/// Give up waiting for the first sentence to end after this many characters.
const LEAD_MAX_CHARS: usize = 240;

const HEADER_WORDS: &[&str] = &[
    "sources",
    "source",
    "references",
    "reference",
    "citations",
    "citation",
    "bibliography",
];

/// Words that may come before or after a header word in a heading.
const LEAD_WORDS: &[&str] = &[
    "your",
    "my",
    "our",
    "the",
    "a",
    "main",
    "key",
    "primary",
    "cited",
    "list",
    "of",
    "here",
    "are",
    "used",
    "library",
    "document",
    "documents",
    "article",
    "articles",
    "and",
];

const MAX_HEADING_WORDS: usize = 5;

#[derive(Debug, PartialEq, Eq)]
enum Line {
    Header,
    Maybe,
    Text,
}

fn in_vocab(w: &str) -> bool {
    HEADER_WORDS.contains(&w) || LEAD_WORDS.contains(&w)
}

/// Lowercase words with markdown and punctuation trimmed; pure markers vanish.
fn words(s: &str) -> Vec<String> {
    s.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn is_heading(ws: &[String]) -> bool {
    !ws.is_empty()
        && ws.len() <= MAX_HEADING_WORDS
        && ws.iter().all(|w| in_vocab(w))
        && ws.iter().any(|w| HEADER_WORDS.contains(&w.as_str()))
}

fn classify(line: &str, complete: bool) -> Line {
    if let Some((prefix, _)) = line.split_once(':') {
        return if is_heading(&words(prefix)) {
            Line::Header
        } else {
            Line::Text
        };
    }
    let ws = words(line);
    if complete {
        return if is_heading(&ws) {
            Line::Header
        } else {
            Line::Text
        };
    }
    if ws.is_empty() {
        return Line::Maybe;
    }
    if ws.len() > MAX_HEADING_WORDS {
        return Line::Text;
    }
    let last_partial = !line.ends_with(char::is_whitespace);
    let (done, partial) = if last_partial {
        (&ws[..ws.len() - 1], ws.last().map(String::as_str))
    } else {
        (&ws[..], None)
    };
    let ok_done = done.iter().all(|w| in_vocab(w));
    let ok_partial = partial.is_none_or(|p| {
        HEADER_WORDS
            .iter()
            .chain(LEAD_WORDS)
            .any(|v| v.starts_with(p))
    });
    if ok_done && ok_partial {
        Line::Maybe
    } else {
        Line::Text
    }
}

#[derive(Debug, Default)]
pub struct AnswerFilter {
    text: String,
    emitted: usize,
    cut: Option<usize>,
    /// The first sentence, held until it ends.
    lead: String,
    lead_done: bool,
    /// Opening sentences dropped so far.
    dropped: u8,
}

/// Opening sentences that may be dropped as filler before the answer starts.
const MAX_DROPPED: u8 = 3;

const GENERAL_PREFIXES: &[&str] = &[
    "based on general knowledge,",
    "based on my general knowledge,",
    "from general knowledge,",
    "from my general knowledge,",
    "using general knowledge,",
];

/// Leading connectives left dangling once the sentence before them is dropped.
const CONNECTIVES: &[&str] = &["however,", "but", "instead,", "that said,"];

/// Remove a leading connective ("However,"), when `dangling` or when it introduces
/// the general-knowledge prefix, then a leading "Based on general knowledge,", and
/// capitalize what follows.
fn strip_general_prefix(t: &str) -> String {
    strip_lead(t, false)
}

fn strip_lead(t: &str, dangling: bool) -> String {
    let lower = t.to_lowercase();
    for c in CONNECTIVES {
        if let Some(rest) = lower.strip_prefix(c)
            && rest.starts_with(' ')
            && t.is_char_boundary(c.len())
        {
            let after = t[c.len()..].trim_start();
            let leads_prefix = GENERAL_PREFIXES
                .iter()
                .any(|p| after.to_lowercase().starts_with(p));
            if dangling || leads_prefix {
                return capitalize(&capitalize_strip(after));
            }
        }
    }
    capitalize_strip(t)
}

fn capitalize(t: &str) -> String {
    let mut c = t.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Remove a leading "Based on general knowledge," and capitalize what follows.
fn capitalize_strip(t: &str) -> String {
    let lower = t.to_lowercase();
    for p in GENERAL_PREFIXES {
        if lower.starts_with(p) && t.is_char_boundary(p.len()) {
            let rest = t[p.len()..].trim_start();
            let mut c = rest.chars();
            return match c.next() {
                Some(first) => first.to_uppercase().chain(c).collect(),
                None => String::new(),
            };
        }
    }
    t.to_string()
}

/// An opening sentence that carries no answer: a library decline, a short note that
/// the answer comes from general knowledge, or (right after a decline) "It only
/// covers...".
fn is_filler(sentence: &str, after_drop: bool) -> bool {
    let s = strip_general_prefix(sentence.trim());
    if is_library_decline(&s) {
        return true;
    }
    let lower = s.to_lowercase();
    if lower.contains("general knowledge") && !s.contains(':') && s.split_whitespace().count() <= 12
    {
        return true;
    }
    after_drop
        && [
            "it only ",
            "it just ",
            "it covers ",
            "it mentions ",
            "the articles ",
            "the results ",
        ]
        .iter()
        .any(|p| lower.starts_with(p))
}

/// Byte index just past the first sentence's end in `t`, once we can tell it ended:
/// a newline, or `.`, `!`, `?` followed by whitespace.
fn first_sentence_end(t: &str) -> Option<usize> {
    let mut it = t.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c == '\n' {
            return Some(i + 1);
        }
        if matches!(c, '.' | '!' | '?')
            && let Some(&(j, next)) = it.peek()
            && next.is_whitespace()
        {
            return Some(j);
        }
    }
    None
}

impl AnswerFilter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add model text. Returns the text that is now safe to show, if any.
    pub fn push(&mut self, s: &str) -> Option<String> {
        if self.cut.is_some() || s.is_empty() {
            return None;
        }
        if self.lead_done {
            self.text.push_str(s);
        } else {
            self.lead.push_str(s);
            loop {
                let start = self.lead.len() - self.lead.trim_start().len();
                let end = first_sentence_end(&self.lead[start..]).map(|e| start + e);
                if end.is_none() && self.lead.chars().count() < LEAD_MAX_CHARS {
                    return None;
                }
                match end {
                    Some(e)
                        if self.dropped < MAX_DROPPED
                            && is_filler(&self.lead[..e], self.dropped > 0) =>
                    {
                        self.dropped += 1;
                        self.lead = self.lead[e..].trim_start().to_string();
                    }
                    _ => {
                        self.lead_done = true;
                        let lead = std::mem::take(&mut self.lead);
                        self.text
                            .push_str(&strip_lead(lead.trim_start(), self.dropped > 0));
                        break;
                    }
                }
            }
            if self.text.is_empty() {
                return None;
            }
        }
        let safe = self.safe_len();
        if safe > self.emitted {
            let out = self.text[self.emitted..safe].to_string();
            self.emitted = safe;
            Some(out)
        } else {
            None
        }
    }

    fn safe_len(&mut self) -> usize {
        let mut start = self.text[..self.emitted]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        loop {
            match self.text[start..].find('\n') {
                Some(rel) => {
                    let line = &self.text[start..start + rel];
                    if classify(line, true) == Line::Header {
                        self.cut = Some(start);
                        return start;
                    }
                    start += rel + 1;
                }
                None => {
                    let line = &self.text[start..];
                    return match classify(line, false) {
                        Line::Header => {
                            self.cut = Some(start);
                            start
                        }
                        Line::Maybe => start.max(self.emitted),
                        Line::Text => self.text.len(),
                    };
                }
            }
        }
    }

    /// End of the stream: resolve an opening still held back (a one-sentence answer),
    /// dropping it if it is filler and trimming "Based on general knowledge,".
    pub fn flush(&mut self) {
        if self.lead_done {
            return;
        }
        self.lead_done = true;
        let lead = std::mem::take(&mut self.lead);
        if !is_filler(&lead, self.dropped > 0) {
            self.text
                .push_str(&strip_lead(lead.trim_start(), self.dropped > 0));
        }
    }

    /// Everything the model wrote before any "Sources:" section.
    pub fn kept(&self) -> &str {
        if !self.lead_done {
            // The whole answer was shorter than its first sentence check.
            // Only reached before `flush`.
            return if is_filler(&self.lead, self.dropped > 0) {
                ""
            } else {
                &self.lead
            };
        }
        match self.cut {
            Some(c) => &self.text[..c],
            None => {
                // A held-back last line can still be a bare header ("Sources").
                let start = self.text.rfind('\n').map(|i| i + 1).unwrap_or(0);
                if classify(&self.text[start..], true) == Line::Header {
                    &self.text[..start]
                } else {
                    &self.text
                }
            }
        }
    }

    /// Text already sent to the UI.
    pub fn emitted(&self) -> &str {
        &self.text[..self.emitted]
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.lead.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chunks: &[&str]) -> (String, String) {
        let mut f = AnswerFilter::new();
        let mut shown = String::new();
        for c in chunks {
            if let Some(s) = f.push(c) {
                shown.push_str(&s);
            }
        }
        (shown, f.kept().to_string())
    }

    #[test]
    fn drops_sources_section_split_across_chunks() {
        let (shown, kept) = run(&[
            "Boil water for",
            " one minute.\n\n",
            "**Sour",
            "ces:**",
            " [1] CDC\n- more",
        ]);
        assert_eq!(shown, "Boil water for one minute.\n\n");
        assert_eq!(kept, "Boil water for one minute.\n\n");
    }

    #[test]
    fn keeps_lines_that_only_start_with_source() {
        let (shown, kept) = run(&["Sour", "ce water from", " a clean spring.\nSources of heat"]);
        assert_eq!(shown, "Source water from a clean spring.\nSources of heat");
        assert_eq!(kept, shown);
    }

    #[test]
    fn bare_heading_line() {
        let (shown, kept) = run(&["Done.\n## Sources\n", "1. thing"]);
        assert_eq!(shown, "Done.\n");
        assert_eq!(kept, "Done.\n");
        let (shown, kept) = run(&["Done.\nReferences"]);
        assert_eq!(shown, "Done.\n");
        assert_eq!(kept, "Done.\n");
    }

    #[test]
    fn lead_words_before_sources() {
        let (shown, _) = run(&["Boil it.\n\n", "Your ", "sources:\n- doc"]);
        assert_eq!(shown, "Boil it.\n\n");
        let (shown, _) = run(&["Ok.\n**Sources used:**\n"]);
        assert_eq!(shown, "Ok.\n");
        let (shown, _) = run(&["Ok.\nThe source of the problem: a leak.\n"]);
        assert_eq!(shown, "Ok.\nThe source of the problem: a leak.\n");
        // A one-sentence answer is held as the opening sentence, then sent at the end.
        let (shown, kept) = run(&["The main idea is simple."]);
        assert_eq!(shown, "");
        assert_eq!(kept, "The main idea is simple.");
    }

    #[test]
    fn plain_text_streams_after_the_first_sentence() {
        let mut f = AnswerFilter::new();
        assert_eq!(f.push("Hello").as_deref(), None);
        assert_eq!(f.push(". Then").as_deref(), Some("Hello. Then"));
        assert_eq!(f.push(" more").as_deref(), Some(" more"));
    }

    fn shown(chunks: &[&str]) -> (String, AnswerFilter) {
        let mut f = AnswerFilter::new();
        let mut out = String::new();
        for c in chunks {
            if let Some(s) = f.push(c) {
                out.push_str(&s);
            }
        }
        (out, f)
    }

    #[test]
    fn drops_library_decline_opening_sentence() {
        let (out, f) = shown(&[
            "The library doesn",
            "'t cover this. ",
            "Canberra is ",
            "the capital.",
        ]);
        // The sentence after a dropped one is held too (it may be "It only covers...").
        assert_eq!(out, "");
        assert_eq!(f.kept(), "Canberra is the capital.");
        let (out, _) = shown(&["The library has nothing on this.\n\nTie a loop. Pull."]);
        assert_eq!(out, "Tie a loop. Pull.");
    }

    #[test]
    fn keeps_normal_and_hedged_openings() {
        let (out, _) = shown(&["Store one gallon ", "per person. Per day."]);
        assert_eq!(out, "Store one gallon per person. Per day.");
        let (out, _) = shown(&["The library doesn't say exactly, but FEMA says three days. More."]);
        assert!(out.starts_with("The library doesn't say exactly"));
    }

    #[test]
    fn short_answer_that_never_ends_a_sentence_is_kept() {
        let (out, f) = shown(&["Yes"]);
        assert_eq!(out, "");
        assert_eq!(f.kept(), "Yes");
        let (_, f) = shown(&["The library doesn't cover this."]);
        assert_eq!(f.kept(), "");
    }

    #[test]
    fn drops_filler_seen_from_the_model() {
        let (out, _) = shown(&[
            "The library contains information about water treatment, but not on knots.  From general knowledge, here is how to tie a bowline: loop it. Then pull.",
        ]);
        assert_eq!(out, "Here is how to tie a bowline: loop it. Then pull.");
        let (out, _) = shown(&[
            "The library doesn't have a guide on sourdough. It only covers emergency food supplies.  Based on general knowledge, here is how: mix flour. Wait.",
        ]);
        assert_eq!(out, "Here is how: mix flour. Wait.");
        let (out, _) = shown(&[
            "I can answer from general knowledge instead.\n\nTo make a starter, mix flour and water. Wait.",
        ]);
        assert_eq!(out, "To make a starter, mix flour and water. Wait.");
        let (out, _) = shown(&[
            "Based on general knowledge, the capital of Australia is Canberra. It is small.",
        ]);
        assert_eq!(out, "The capital of Australia is Canberra. It is small.");
    }

    #[test]
    fn keeps_it_only_when_nothing_was_dropped() {
        let (out, _) = shown(&["It only takes a minute. Boil the water."]);
        assert_eq!(out, "It only takes a minute. Boil the water.");
    }

    #[test]
    fn flush_trims_a_held_one_sentence_answer() {
        let (out, mut f) =
            shown(&["Based on general knowledge, the capital of Australia is Canberra."]);
        assert_eq!(out, "");
        f.flush();
        assert_eq!(f.kept(), "The capital of Australia is Canberra.");
        let (_, mut f) = shown(&["The library doesn't cover this."]);
        f.flush();
        assert_eq!(f.kept(), "");
    }

    #[test]
    fn drops_dangling_however_and_prefix_after_it() {
        let (out, _) = shown(&[
            "The library doesn't cover this. However, general advice says one year. More.",
        ]);
        assert_eq!(out, "General advice says one year. More.");
        let (out, _) =
            shown(&["However, from general knowledge, Canberra has 530,000 people. More."]);
        assert_eq!(out, "Canberra has 530,000 people. More.");
        let (out, _) = shown(&["However, boiling works. More."]);
        assert_eq!(out, "However, boiling works. More.");
    }
}
