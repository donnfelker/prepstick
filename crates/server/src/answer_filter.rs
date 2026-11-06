//! Streams answer text to the UI while holding back anything that could be the start
//! of a model-written "Sources:" section. Once such a line appears, the rest of the
//! answer is dropped: the server builds the real sources itself.
//!
//! A sources heading is a short line (at most [`MAX_HEADING_WORDS`] words before any
//! colon) made only of [`HEADER_WORDS`] and [`LEAD_WORDS`], with at least one header
//! word: "Sources:", "**Your sources:**", "## References", "Sources used:".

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
        self.text.push_str(s);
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

    /// Everything the model wrote before any "Sources:" section.
    pub fn kept(&self) -> &str {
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
        self.text.is_empty()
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
        let (shown, _) = run(&["The main idea is simple."]);
        assert_eq!(shown, "The main idea is simple.");
    }

    #[test]
    fn plain_text_streams_immediately() {
        let mut f = AnswerFilter::new();
        assert_eq!(f.push("Hello").as_deref(), Some("Hello"));
        assert_eq!(f.push(" there").as_deref(), Some(" there"));
    }
}
