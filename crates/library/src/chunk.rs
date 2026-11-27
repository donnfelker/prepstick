//! Split article text into passages of about [`TARGET_CHARS`] characters.
//!
//! Rules:
//! - Split on paragraph boundaries (blank lines) first, then sentence boundaries,
//!   then word boundaries. Never split inside a word unless a single "word" is
//!   longer than a whole passage (a URL or a run of symbols).
//! - A heading (a markdown `#` line) always travels with the text that follows it,
//!   so a passage never ends with a dangling heading. A heading starts a new
//!   passage when the current one already holds at least [`MIN_CHARS`].
//! - A heading with nothing under it before the next heading of the same or a higher
//!   level is dropped (a "Gallery" whose pictures were removed). A picture marker
//!   counts as something; a page marker does not.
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

    for para in without_empty_sections(paragraphs(&normalized)) {
        // Page and picture markers travel with the text that follows them, like
        // headings, but never start a new passage on their own.
        if is_marker(&para) {
            pending_headings.push(para);
            continue;
        }
        if is_heading(&para) {
            if pending_headings.iter().all(|p| is_marker(p)) && clen(&cur) >= min {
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

/// A picture that goes with a passage: `path` is relative to the pack folder
/// (`images/<file>`), and it is shown before paragraph `at` of the passage text
/// (paragraphs are separated by blank lines; `at` equal to the paragraph count means
/// after the last one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkImage {
    pub path: String,
    pub alt: String,
    pub at: u32,
}

/// One passage with what the markers around it said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub text: String,
    /// PDF page (1-based) the passage starts on, from `<!-- page N -->` lines.
    pub page: Option<u32>,
    pub images: Vec<ChunkImage>,
}

/// `<!-- page N -->` on a line of its own: the PDF page that starts here.
pub fn page_marker(block: &str) -> Option<u32> {
    let inner = block
        .trim()
        .strip_prefix("<!-- page ")?
        .strip_suffix("-->")?
        .trim();
    inner.parse().ok().filter(|n| *n > 0)
}

/// `![alt](images/<file> "<source url>")` on a line of its own: a picture kept from
/// the original page. Returns (path, alt). Only `images/` paths count, so markdown
/// image syntax inside other text is left alone.
pub fn image_marker(block: &str) -> Option<(String, String)> {
    let t = block.trim();
    if t.contains('\n') {
        return None;
    }
    let rest = t.strip_prefix("![")?;
    let close = rest.find("](")?;
    let alt = &rest[..close];
    let inner = rest[close + 2..].strip_suffix(')')?;
    let path = inner.split_whitespace().next()?;
    let name = path.strip_prefix("images/")?;
    if !is_plain_file_name(name) || alt.contains(['[', ']']) {
        return None;
    }
    Some((path.to_string(), alt.trim().to_string()))
}

fn is_marker(para: &str) -> bool {
    page_marker(para).is_some() || image_marker(para).is_some()
}

/// A file name with no folders: letters, digits, `.`, `_`, `-`, not starting with `.`.
pub fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// [`chunk_text`], then take page and picture markers out of each passage. Text with
/// no markers gives exactly the passages [`chunk_text`] gives. A passage's page is the
/// page in effect at its first paragraph. A passage left with no text (only markers)
/// hands its pictures to the passage before it.
pub fn chunk_annotated(text: &str) -> Vec<Chunk> {
    let mut out: Vec<Chunk> = Vec::new();
    let mut page: Option<u32> = None;
    let mut orphans: Vec<ChunkImage> = Vec::new();
    for raw in chunk_text(text) {
        let mut blocks: Vec<&str> = Vec::new();
        let mut images = std::mem::take(&mut orphans);
        let mut first_page = None;
        for b in raw.split("\n\n") {
            if let Some(n) = page_marker(b) {
                page = Some(n);
                continue;
            }
            if let Some((path, alt)) = image_marker(b) {
                images.push(ChunkImage {
                    path,
                    alt,
                    at: blocks.len() as u32,
                });
                continue;
            }
            if blocks.is_empty() {
                first_page = page;
            }
            blocks.push(b);
        }
        if blocks.is_empty() {
            match out.last_mut() {
                Some(prev) => {
                    let n = prev.text.split("\n\n").count() as u32;
                    prev.images
                        .extend(images.into_iter().map(|i| ChunkImage { at: n, ..i }));
                }
                None => {
                    orphans = images
                        .into_iter()
                        .map(|i| ChunkImage { at: 0, ..i })
                        .collect()
                }
            }
            continue;
        }
        out.push(Chunk {
            text: blocks.join("\n\n"),
            page: first_page,
            images,
        });
    }
    out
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

/// `text` with every heading that has nothing under it removed (the rule in the module
/// docs), paragraphs joined by blank lines. Used by the pack converters too.
pub fn drop_empty_sections(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = without_empty_sections(paragraphs(&normalized)).join("\n\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn heading_level(para: &str) -> Option<usize> {
    is_heading(para).then(|| para.trim_start().chars().take_while(|c| *c == '#').count())
}

fn without_empty_sections(paras: Vec<String>) -> Vec<String> {
    let has_body = |i: usize, level: usize| {
        for p in &paras[i + 1..] {
            match heading_level(p) {
                Some(n) if n <= level => return false,
                Some(_) => {}
                None if page_marker(p).is_none() => return true,
                None => {}
            }
        }
        false
    };
    let keep: Vec<bool> = paras
        .iter()
        .enumerate()
        .map(|(i, p)| heading_level(p).is_none_or(|n| has_body(i, n)))
        .collect();
    paras
        .into_iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(p))
        .collect()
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
    fn headings_with_nothing_under_them_are_dropped() {
        let text = "# Afterimage\n\nText.\n\n## Gallery\n\n## Causes\n\n### Early\n\nMore.\n\n## Images\n\n### Additional images\n\n<!-- page 4 -->\n\n## Figures\n\n![A map](images/a.png)\n\n## Notes\n";
        assert_eq!(
            drop_empty_sections(text),
            "# Afterimage\n\nText.\n\n## Causes\n\n### Early\n\nMore.\n\n<!-- page 4 -->\n\n## Figures\n\n![A map](images/a.png)\n"
        );
        let chunks = chunk_with("# A\n\nBody text here.\n\n## Gallery\n", 1500, 1);
        assert_eq!(chunks, vec!["# A\n\nBody text here.".to_string()]);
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
    fn markers_leave_the_text_and_set_page_and_pictures() {
        let body = format!("{}.", words(100, "bleach"));
        let text = format!(
            "<!-- page 3 -->\n\n# Water\n\n{body}\n\n<!-- page 4 -->\n\n![A pot of boiling water](images/ab12.png \"https://www.epa.gov/x.png\")\n\n{body}\n\n<!-- page 5 -->\n\n## Storage\n\n{body}"
        );
        let chunks = chunk_annotated(&text);
        assert!(!chunks.is_empty());
        for c in &chunks {
            assert!(!c.text.contains("<!--"), "{}", c.text);
            assert!(!c.text.contains("!["), "{}", c.text);
        }
        assert_eq!(chunks[0].page, Some(3));
        assert!(chunks[0].text.starts_with("# Water"));
        let with_img: Vec<_> = chunks.iter().filter(|c| !c.images.is_empty()).collect();
        assert_eq!(with_img.len(), 1);
        let img = &with_img[0].images[0];
        assert_eq!(img.path, "images/ab12.png");
        assert_eq!(img.alt, "A pot of boiling water");
        let paras: Vec<&str> = with_img[0].text.split("\n\n").collect();
        assert!(paras[img.at as usize].starts_with("bleach"), "{paras:?}");
        let storage = chunks
            .iter()
            .find(|c| c.text.contains("## Storage"))
            .unwrap();
        assert_eq!(storage.page, Some(5));
    }

    #[test]
    fn no_markers_means_the_same_passages() {
        let body = format!("{}.", words(100, "water"));
        let text = format!("# T\n\n{body}\n\n{body}\n\n## S\n\n{body}\n\n{body}");
        let a: Vec<String> = chunk_annotated(&text).into_iter().map(|c| c.text).collect();
        assert_eq!(a, chunk_text(&text));
        assert!(
            chunk_annotated(&text)
                .iter()
                .all(|c| c.page.is_none() && c.images.is_empty())
        );
    }

    #[test]
    fn trailing_picture_goes_to_the_last_passage() {
        let c = chunk_annotated("Para one.\n\n![](images/x.jpg)");
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].text, "Para one.");
        assert_eq!(c[0].images[0].at, 1);
    }

    #[test]
    fn marker_parsing() {
        assert_eq!(page_marker("<!-- page 12 -->"), Some(12));
        assert_eq!(page_marker("<!-- page 0 -->"), None);
        assert_eq!(page_marker("<!-- pages 1 -->"), None);
        assert_eq!(
            image_marker("![Alt](images/a-1.png \"https://x\")"),
            Some(("images/a-1.png".into(), "Alt".into()))
        );
        assert_eq!(image_marker("![Alt](https://x/a.png)"), None);
        assert_eq!(image_marker("![Alt](images/../a.png)"), None);
        assert_eq!(image_marker("See ![Alt](images/a.png)"), None);
    }

    #[test]
    fn unicode_counts_characters() {
        let text = vec!["Água potável é essencial."; 200].join(" ");
        for c in chunk_text(&text) {
            assert!(clen(&c) <= TARGET_CHARS);
        }
    }
}
