//! Split article text into passages of about [`TARGET_CHARS`] characters.
//!
//! Rules:
//! - Split on paragraph boundaries (blank lines) first, then sentence boundaries,
//!   then word boundaries. Never split inside a word unless a single "word" is
//!   longer than a whole passage (a URL or a run of symbols).
//! - A heading (a markdown `#` line) always travels with the text that follows it,
//!   so a passage never ends with a dangling heading. A heading starts a new
//!   passage when the current one already holds at least [`MIN_CHARS`].
//! - Lengths are counted in characters, not bytes.

/// Aim for passages about this long.
pub const TARGET_CHARS: usize = 1500;
/// A heading starts a new passage once the current one is at least this long.
pub const MIN_CHARS: usize = 500;

/// Split `text` into passages. Returns an empty list for blank text.
pub fn chunk_text(text: &str) -> Vec<String> {
    chunk_with(text, TARGET_CHARS, MIN_CHARS)
}

/// [`chunk_text`] with explicit sizes (used by tests).
pub fn chunk_with(text: &str, target: usize, min: usize) -> Vec<String> {
    let target = target.max(1);
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut pending_headings: Vec<String> = Vec::new();

    for para in paragraphs(&normalized) {
        if is_heading(&para) {
            if pending_headings.is_empty() && clen(&cur) >= min {
                flush(&mut chunks, &mut cur);
            }
            pending_headings.push(para);
            continue;
        }

        let pieces = if clen(&para) > target {
            split_long(&para, target)
        } else {
            vec![para]
        };
        for (i, piece) in pieces.into_iter().enumerate() {
            let block = if i == 0 && !pending_headings.is_empty() {
                let mut b = pending_headings.join("\n\n");
                pending_headings.clear();
                b.push_str("\n\n");
                b.push_str(&piece);
                b
            } else {
                piece
            };
            if !cur.is_empty() && clen(&cur) + 2 + clen(&block) > target {
                flush(&mut chunks, &mut cur);
            }
            if !cur.is_empty() {
                cur.push_str("\n\n");
            }
            cur.push_str(&block);
        }
    }
    // Headings at the very end of the text have nothing to attach to.
    if !pending_headings.is_empty() {
        if !cur.is_empty() {
            cur.push_str("\n\n");
        }
        cur.push_str(&pending_headings.join("\n\n"));
    }
    flush(&mut chunks, &mut cur);
    chunks
}

fn clen(s: &str) -> usize {
    s.chars().count()
}

fn flush(chunks: &mut Vec<String>, cur: &mut String) {
    let t = cur.trim();
    if !t.is_empty() {
        chunks.push(t.to_string());
    }
    cur.clear();
}

/// Paragraphs: runs of non-blank lines, trimmed at the ends.
fn paragraphs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                out.push(cur.join("\n").trim().to_string());
                cur.clear();
            }
        } else if is_heading(line) && !cur.is_empty() {
            // A heading line glued to the paragraph above still starts its own block.
            out.push(cur.join("\n").trim().to_string());
            cur.clear();
            out.push(line.trim().to_string());
        } else if !cur.is_empty() && cur.len() == 1 && is_heading(cur[0]) {
            out.push(cur[0].trim().to_string());
            cur.clear();
            cur.push(line.trim_end());
        } else {
            cur.push(line.trim_end());
        }
    }
    if !cur.is_empty() {
        out.push(cur.join("\n").trim().to_string());
    }
    out.retain(|p| !p.is_empty());
    out
}

/// A markdown ATX heading: one to six `#` then a space.
pub(crate) fn is_heading(para: &str) -> bool {
    let t = para.trim_start();
    if t.contains('\n') {
        return false;
    }
    let hashes = t.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&hashes) && t[hashes..].starts_with(' ')
}

/// Split one long paragraph into pieces of at most `target` characters.
fn split_long(para: &str, target: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut cur = String::new();
    for sentence in sentences(para) {
        let units = if clen(&sentence) > target {
            split_words(&sentence, target)
        } else {
            vec![sentence]
        };
        for unit in units {
            let sep = if cur.is_empty() { 0 } else { 1 };
            if !cur.is_empty() && clen(&cur) + sep + clen(&unit) > target {
                pieces.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(&unit);
        }
    }
    if !cur.is_empty() {
        pieces.push(cur);
    }
    pieces
}

/// Sentences: split after `.`, `!`, `?` (optionally followed by closing quotes or
/// brackets) when whitespace follows, and at line breaks (list items).
fn sentences(para: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = para.chars().collect();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let mut end = None;
        if c == '\n' {
            end = Some(i);
        } else if matches!(c, '.' | '!' | '?') {
            let mut j = i + 1;
            while j < chars.len() && matches!(chars[j], '"' | '\'' | ')' | ']' | '”' | '’') {
                j += 1;
            }
            if j >= chars.len() || chars[j].is_whitespace() {
                end = Some(j);
            }
        }
        if let Some(e) = end {
            let s: String = chars[start..e].iter().collect();
            let s = s.trim();
            if !s.is_empty() {
                out.push(s.to_string());
            }
            start = e;
            i = e.max(i + 1);
            continue;
        }
        i += 1;
    }
    let rest: String = chars[start.min(chars.len())..].iter().collect();
    let rest = rest.trim();
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

/// Pack words into pieces of at most `target` characters. A single word longer
/// than `target` is cut at character boundaries (nothing else is possible).
fn split_words(text: &str, target: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let wlen = clen(word);
        if wlen > target {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            let chars: Vec<char> = word.chars().collect();
            for part in chars.chunks(target) {
                out.push(part.iter().collect());
            }
            continue;
        }
        let sep = if cur.is_empty() { 0 } else { 1 };
        if !cur.is_empty() && clen(&cur) + sep + wlen > target {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(n: usize, word: &str) -> String {
        vec![word; n].join(" ")
    }

    #[test]
    fn blank_text_has_no_passages() {
        assert!(chunk_text("").is_empty());
        assert!(chunk_text("  \n\n \r\n ").is_empty());
    }

    #[test]
    fn short_text_is_one_passage() {
        let chunks = chunk_text("# Water\n\nStore one gallon per person per day.");
        assert_eq!(
            chunks,
            vec!["# Water\n\nStore one gallon per person per day."]
        );
    }

    #[test]
    fn passages_stay_near_target_and_split_on_paragraphs() {
        let para = format!("{}.", words(60, "water")); // ~360 chars
        let text = vec![para.clone(); 12].join("\n\n");
        let chunks = chunk_text(&text);
        assert!(chunks.len() >= 3, "{}", chunks.len());
        for c in &chunks {
            assert!(clen(c) <= TARGET_CHARS, "{}", clen(c));
            // Every passage is made of whole paragraphs.
            for p in c.split("\n\n") {
                assert_eq!(p, para);
            }
        }
    }

    #[test]
    fn never_splits_mid_word() {
        let text = (0..400)
            .map(|i| format!("word{i}"))
            .collect::<Vec<_>>()
            .join(" "); // one huge paragraph with no sentence ends
        let chunks = chunk_with(&text, 200, 50);
        assert!(chunks.len() > 5);
        let rejoined = chunks.join(" ");
        assert_eq!(rejoined, text);
        for c in &chunks {
            assert!(clen(c) <= 200);
            for w in c.split_whitespace() {
                assert!(w.starts_with("word"), "split word: {w}");
            }
        }
    }

    #[test]
    fn long_paragraph_splits_on_sentences() {
        let sentence = "Boil the water for one full minute and let it cool.";
        let para = vec![sentence; 80].join(" ");
        let chunks = chunk_text(&para);
        assert!(chunks.len() >= 2);
        for c in &chunks {
            assert!(c.ends_with('.'), "chunk ends mid-sentence: {c:?}");
            assert!(clen(c) <= TARGET_CHARS);
        }
    }

    #[test]
    fn headings_attach_to_the_passage_they_start() {
        let body = format!("{}.", words(100, "bleach")); // ~700 chars
        let text =
            format!("# Title\n\n{body}\n\n{body}\n\n## Boiling\n\n{body}\n\n## Storage\n\n{body}");
        let chunks = chunk_text(&text);
        for c in &chunks {
            let last = c.split("\n\n").last().unwrap();
            assert!(!is_heading(last), "passage ends with a heading: {c:?}");
        }
        assert!(chunks.iter().any(|c| c.starts_with("## Boiling\n\n")));
        assert!(chunks.iter().any(|c| c.starts_with("## Storage\n\n")));
        assert!(chunks[0].starts_with("# Title\n\n"));
    }

    #[test]
    fn heading_before_a_long_paragraph_stays_with_its_first_piece() {
        let long = vec!["A sentence about kits."; 150].join(" ");
        let text = format!("Intro text.\n\n## Kit\n\n{long}");
        let chunks = chunk_with(&text, 600, 10);
        let idx = chunks
            .iter()
            .position(|c| c.contains("## Kit"))
            .expect("heading kept");
        assert!(chunks[idx].starts_with("## Kit\n\nA sentence"));
    }

    #[test]
    fn heading_glued_to_text_is_detected() {
        let chunks = chunk_with("Para one.\n## Next\nPara two.", 15, 5);
        assert_eq!(chunks, vec!["Para one.", "## Next\n\nPara two."]);
    }

    #[test]
    fn hashtag_is_not_a_heading() {
        assert!(!is_heading("#SummerReady"));
        assert!(is_heading("### Boiling"));
        assert!(!is_heading("####### too deep"));
    }

    #[test]
    fn unicode_counts_characters() {
        let text = vec!["Água potável é essencial."; 200].join(" ");
        for c in chunk_text(&text) {
            assert!(clen(&c) <= TARGET_CHARS);
        }
    }
}
