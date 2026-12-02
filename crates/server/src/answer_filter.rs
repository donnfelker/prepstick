//! Streams answer text to the UI while holding back anything that could be the start
//! of a model-written "Sources:" section. Once such a line appears, the rest of the
//! answer is dropped: the server builds the real sources itself.
//!
//! A sources heading is a short line (at most [`MAX_HEADING_WORDS`] words before any
//! colon) made only of [`HEADER_WORDS`] and [`LEAD_WORDS`], with at least one header
//! word: "Sources:", "**Your sources:**", "## References", "Sources used:".
//!
//! It also checks the answer's opening. Sentences there that only say the library had
//! nothing ("The library doesn't cover this.", "It only covers kits.") are dropped, and
//! a leading "Based on general knowledge," is trimmed: the UI's general-answer warning
//! already says both. Only sentences that open like one of those patterns are held
//! back, and only until the text can no longer match one; any other opening streams at
//! once. A sentence is dropped only when it matches a pattern as a whole.

use prepstick_library::citations::{could_be_library_decline, is_library_decline};

/// Give up waiting for a possible filler sentence to end after this many characters.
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
    /// For answers about photos: removes safety verdicts before anything else
    /// (`crate::photo_rules`).
    guard: Option<crate::photo_rules::PhotoGuard>,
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

/// Openings of a short note that the answer comes from general knowledge ("I can
/// answer from general knowledge instead.").
const GK_STARTERS: &[&str] = &[
    "i can ",
    "i'll ",
    "i will ",
    "i'm going to ",
    "i am going to ",
    "here is ",
    "here's ",
    "this answer ",
    "this is ",
    "the answer below ",
    "the following ",
    "answering ",
    "below is ",
];

/// Right after a dropped decline, these openings are dropped too ("It only covers
/// emergency food.").
const AFTER_DROP_ALWAYS: &[&str] = &[
    "it only ",
    "it just ",
    "it covers only ",
    "it mentions only ",
    "the library only ",
    "they only ",
    "the articles only ",
    "the results only ",
    "it focuses on ",
];

/// Right after a dropped decline, these are dropped only when they also say "only"
/// ("It covers food storage only."). "It covers the basics: ..." is kept.
const AFTER_DROP_IF_ONLY: &[&str] = &["it covers ", "it mentions ", "it has "];

/// Lowercase, straight apostrophes, single spaces; a trailing space is kept.
fn norm(t: &str) -> String {
    let mut n = t
        .to_lowercase()
        .replace(['\u{2019}', '\u{2018}'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if t.ends_with(char::is_whitespace) && !n.is_empty() {
        n.push(' ');
    }
    n
}

/// `o` could still be what `s` turns into, or `s` already opens with `o`.
fn opener_matches(s: &str, o: &str) -> bool {
    o.starts_with(s) || s.starts_with(o)
}

/// An opening sentence that carries no answer: a library decline, a short note that
/// the answer comes from general knowledge, or (right after a decline) "It only
/// covers...". Every rule is anchored at the start of the sentence.
fn is_filler(sentence: &str, after_drop: bool) -> bool {
    let s = strip_general_prefix(sentence.trim());
    if is_library_decline(&s) {
        return true;
    }
    let lower = norm(&s);
    if GK_STARTERS.iter().any(|p| lower.starts_with(p))
        && lower.contains("general knowledge")
        && !s.contains(':')
        && s.split_whitespace().count() <= 12
    {
        return true;
    }
    after_drop
        && (AFTER_DROP_ALWAYS.iter().any(|p| lower.starts_with(p))
            || (AFTER_DROP_IF_ONLY.iter().any(|p| lower.starts_with(p))
                && lower.contains(" only")
                && !s.contains(':')))
}

/// True while `partial` (an opening sentence still being written) could still become
/// filler or start with a prefix that gets trimmed. Once false, it can stream.
fn could_be_filler(partial: &str, after_drop: bool) -> bool {
    let n = norm(partial.trim_start());
    let mut s = n.as_str();
    for c in CONNECTIVES {
        let c_sp = format!("{c} ");
        if c_sp.starts_with(s) {
            return true;
        }
        if let Some(rest) = s.strip_prefix(c_sp.as_str()) {
            s = rest;
            break;
        }
    }
    for p in GENERAL_PREFIXES {
        let p_sp = format!("{p} ");
        if p_sp.starts_with(s) {
            return true;
        }
        if let Some(rest) = s.strip_prefix(p_sp.as_str()) {
            s = rest;
            break;
        }
    }
    could_be_library_decline(s)
        || GK_STARTERS.iter().any(|o| opener_matches(s, o))
        || (after_drop
            && AFTER_DROP_ALWAYS
                .iter()
                .chain(AFTER_DROP_IF_ONLY)
                .any(|o| opener_matches(s, o)))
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

    /// A filter for an answer about a photo: it also runs the photo guard (prompt
    /// leaks, "safe to eat" verdicts, and nature-mode sentences; `crate::photo_rules`).
    pub fn with_photo_guard(guard: crate::photo_rules::PhotoGuard) -> Self {
        Self {
            guard: Some(guard),
            ..Self::default()
        }
    }

    /// Sentences the photo guard removed for safety (verdicts and nature mode).
    pub fn verdicts_removed(&self) -> u32 {
        self.guard.as_ref().map_or(0, |g| g.removed_total())
    }

    /// Sentences the photo guard dropped because they repeat the prompt.
    pub fn prompt_leaks(&self) -> u32 {
        self.guard.as_ref().map_or(0, |g| g.leaks)
    }

    /// The photo guard is in nature mode (a plant, mushroom, berry, or animal).
    pub fn photo_nature(&self) -> bool {
        self.guard.as_ref().is_some_and(|g| g.nature())
    }

    /// Add model text. Returns the text that is now safe to show, if any.
    pub fn push(&mut self, s: &str) -> Option<String> {
        match self.guard.as_mut() {
            Some(g) => {
                let passed = g.push(s);
                self.push_text(&passed)
            }
            None => self.push_text(s),
        }
    }

    fn push_text(&mut self, s: &str) -> Option<String> {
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
                if end.is_none()
                    && self.lead.chars().count() < LEAD_MAX_CHARS
                    && could_be_filler(&self.lead[start..], self.dropped > 0)
                {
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
        if let Some(rest) = self.guard.as_mut().map(|g| g.flush())
            && !rest.is_empty()
        {
            // Not shown yet: `final_text` sends whatever the UI has not seen, so the
            // text counts as kept but not emitted.
            if let Some(out) = self.push_text(&rest) {
                self.emitted -= out.len();
            }
        }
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
        // A one-sentence answer that cannot be filler streams right away.
        let (shown, kept) = run(&["The main idea is simple."]);
        assert_eq!(shown, "The main idea is simple.");
        assert_eq!(kept, "The main idea is simple.");
    }

    #[test]
    fn plain_text_streams_at_once() {
        let mut f = AnswerFilter::new();
        assert_eq!(f.push("Hello").as_deref(), Some("Hello"));
        assert_eq!(f.push(". Then").as_deref(), Some(". Then"));
        assert_eq!(f.push(" more").as_deref(), Some(" more"));
    }

    /// Holdback lasts only while the opening could still be filler: "The" might become
    /// "The library doesn't cover this", "The water" cannot.
    #[test]
    fn holdback_ends_when_no_filler_pattern_can_match() {
        let mut f = AnswerFilter::new();
        assert_eq!(f.push("The").as_deref(), None);
        assert_eq!(f.push(" water").as_deref(), Some("The water"));
        assert_eq!(f.push(" is safe.").as_deref(), Some(" is safe."));

        let mut f = AnswerFilter::new();
        assert_eq!(f.push("The library").as_deref(), None);
        assert_eq!(f.push("'s FEMA guide").as_deref(), None);
        // The sentence ends; it is content, so it all comes out.
        assert_eq!(
            f.push(" says to store water. More").as_deref(),
            Some("The library's FEMA guide says to store water. More")
        );

        // "Based on general knowledge," is held, then trimmed as soon as it is complete.
        let mut f = AnswerFilter::new();
        assert_eq!(f.push("Based on general").as_deref(), None);
        assert_eq!(f.push(" knowledge, boil it").as_deref(), Some("Boil it"));

        // A single long sentence streams word by word, not in one piece at the end.
        let mut f = AnswerFilter::new();
        let mut deltas = 0;
        for w in "Store one gallon of water per person per day for at least three days."
            .split_inclusive(' ')
        {
            if f.push(w).is_some() {
                deltas += 1;
            }
        }
        assert!(deltas > 10, "streamed in {deltas} pieces");
    }

    /// Only whole sentences that match a filler pattern are dropped. A content sentence
    /// that names the library or has a negation is kept, so a regenerated answer never
    /// opens mid-thought ("They advise rotating stock...").
    #[test]
    fn content_opening_is_never_dropped() {
        for text in [
            "The library's FEMA guide says stored water does not go bad if sealed. They advise rotating stock every six months.",
            "The FEMA document in the library does not set a shelf life. They advise rotating stock every six months.",
            "Commercially bottled water does not need rotating. They advise rotating stock every six months.",
            "The articles recommend boiling for one minute; they do not mention altitude. More.",
            "I don't think you need to boil sealed water. They advise rotating stock.",
        ] {
            let mut f = AnswerFilter::new();
            let mut out = String::new();
            for w in text.split_inclusive(' ') {
                if let Some(s) = f.push(w) {
                    out.push_str(&s);
                }
            }
            f.flush();
            assert_eq!(f.kept(), text, "dropped content");
            assert_eq!(out.trim_end(), text.trim_end());
        }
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
        // The sentence after a dropped one streams once it cannot be "It only covers...".
        assert_eq!(out, "Canberra is the capital.");
        assert_eq!(f.kept(), "Canberra is the capital.");
        // "It only covers..." right after a decline is dropped too.
        let (out, _) = shown(&["The library doesn't cover this. It only covers kits. Boil it."]);
        assert_eq!(out, "Boil it.");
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
        assert_eq!(out, "Yes");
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
        assert_eq!(out, "The capital of Australia is Canberra.");
        f.flush();
        assert_eq!(f.kept(), "The capital of Australia is Canberra.");
        // A held one-sentence decline is dropped at the end.
        let (out, mut f) = shown(&["The library has nothing on that"]);
        assert_eq!(out, "");
        f.flush();
        assert_eq!(f.kept(), "");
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
