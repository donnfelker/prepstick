//! PDF to markdown for the manuals: `pdftotext` (poppler, build time only) gives one
//! text block per page separated by form feeds. Cleanup removes running headers and
//! footers (lines repeated on many pages), page numbers, and line-end hyphenation,
//! joins wrapped lines into paragraphs, and marks headings. The text is then split
//! into one article per chapter so citations point somewhere useful.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Run `pdftotext` on a file and return the raw text (pages split by `\x0c`).
pub fn pdftotext(path: &Path) -> Result<String> {
    let out = Command::new("pdftotext")
        .args(["-enc", "UTF-8", "-q"])
        .arg(path)
        .arg("-")
        .output()
        .context("running pdftotext (install poppler: brew install poppler)")?;
    if !out.status.success() {
        bail!(
            "pdftotext failed on {}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Key for spotting repeated header and footer lines: digits blanked, case folded.
fn line_key(l: &str) -> String {
    l.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                '0'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_page_number(l: &str) -> bool {
    let t = l.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    let lower = lower.strip_prefix("page ").unwrap_or(&lower);
    // 12, iv, 2-14, A-3, 12 of 40
    lower.chars().all(|c| c.is_ascii_digit())
        || (lower.len() <= 6 && lower.chars().all(|c| "ivxlc".contains(c)))
        || lower.split_once('-').is_some_and(|(a, b)| {
            a.len() <= 2
                && !a.is_empty()
                && a.chars().all(|c| c.is_ascii_alphanumeric())
                && !b.is_empty()
                && b.chars().all(|c| c.is_ascii_digit())
        })
        || lower.split_once(" of ").is_some_and(|(a, b)| {
            a.chars().all(|c| c.is_ascii_digit()) && b.chars().all(|c| c.is_ascii_digit())
        })
}

/// A chapter heading line: "Chapter 2", "CHAPTER 12", "Appendix A", or with the
/// name on the same line after a dash or colon ("CHAPTER 2 - PSYCHOLOGY OF
/// SURVIVAL"). The Peace Corps manuals' short form, "Ch 1: Botany" or "Ch. 5: Soil
/// Preparation", counts only with the colon and a name, and reads as "Chapter N".
/// Returns (key such as "chapter 2", heading such as "Chapter 2", name if on the
/// same line).
pub fn chapter_parts(l: &str) -> Option<(String, String, Option<String>)> {
    let t = l.trim();
    if is_toc_line(t) || t.len() > 100 {
        return None;
    }
    let mut w = t.splitn(3, char::is_whitespace);
    let kind = w.next()?;
    let raw_num = w.next()?;
    let num = raw_num.trim_end_matches([':', '.']);
    let rest = w.next().map(str::trim).unwrap_or("");
    let mut lkind = kind.to_ascii_lowercase();
    let mut kind = kind.to_string();
    let short = matches!(lkind.as_str(), "ch" | "ch.");
    // "Appendix A: Useful Information": the colon right after the number separates the name.
    let colon = raw_num.ends_with(':') && !rest.is_empty();
    if short {
        // "Ch 1 of the manual" is prose; the short form needs "Ch N: Name".
        if !colon {
            return None;
        }
        lkind = "chapter".into();
        kind = "Chapter".into();
    }
    let ok_num = match lkind.as_str() {
        "chapter" => !num.is_empty() && num.len() <= 3 && num.chars().all(|c| c.is_ascii_digit()),
        "appendix" | "annex" => {
            (num.len() == 1 && num.chars().all(|c| c.is_ascii_alphabetic()))
                // "Appendix 1: Resources" (Peace Corps): a number only in the colon form,
                // or alone on its line (the markdown heading "## Appendix 1").
                || ((colon || rest.is_empty())
                    && !num.is_empty()
                    && num.len() <= 2
                    && num.chars().all(|c| c.is_ascii_digit()))
        }
        _ => false,
    };
    if !ok_num {
        return None;
    }
    let name = if rest.is_empty() {
        None
    } else {
        let r = rest.trim_start_matches(['-', '–', '—', ':']).trim();
        // Only a separated name, or an all-caps one; "Chapter 1 provides..." is prose.
        let separated = rest.len() != r.len() || colon;
        let caps = r
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_uppercase());
        if r.is_empty() || !(separated || caps) || r.ends_with('.') {
            return None;
        }
        Some(title_case_if_caps(r))
    };
    let heading = format!("{} {}", sentence_word(&kind), num.to_ascii_uppercase());
    Some((
        format!("{lkind} {}", num.to_ascii_lowercase()),
        heading,
        name,
    ))
}

fn sentence_word(w: &str) -> String {
    let l = w.to_ascii_lowercase();
    let mut c = l.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
        None => l,
    }
}

/// Key of a chapter heading line ("chapter 2"), see [`chapter_parts`].
pub fn chapter_key(l: &str) -> Option<String> {
    chapter_parts(l).map(|p| p.0)
}

/// Table of contents lines with dot leaders ("Water ........ 3-1").
fn is_toc_line(l: &str) -> bool {
    l.contains(".....") || l.contains(". . . . .")
}

/// Remove headers, footers, page numbers, and table of contents leader lines.
/// Chapter heading lines are kept even though they repeat as running headers; the
/// markdown step drops the repeats. The line right after a chapter heading (its
/// name) is kept too. Returns cleaned lines per page.
pub fn clean_pages(raw: &str) -> Vec<Vec<String>> {
    let pages: Vec<Vec<&str>> = raw.split('\x0c').map(|p| p.lines().collect()).collect();
    // Count keys among the first and last 3 non-blank lines of each page.
    let mut edge_counts: HashMap<String, usize> = HashMap::new();
    for p in &pages {
        let nb: Vec<&&str> = p.iter().filter(|l| !l.trim().is_empty()).collect();
        let mut seen = std::collections::HashSet::new();
        for l in nb.iter().take(3).chain(nb.iter().rev().take(3)) {
            let k = line_key(l);
            if !k.is_empty() && seen.insert(k.clone()) {
                *edge_counts.entry(k).or_insert(0) += 1;
            }
        }
    }
    let threshold = (pages.len() / 5).max(3);
    pages
        .iter()
        .map(|p| {
            let nb: Vec<usize> = p
                .iter()
                .enumerate()
                .filter(|(_, l)| !l.trim().is_empty())
                .map(|(i, _)| i)
                .collect();
            let edge: std::collections::HashSet<usize> = nb
                .iter()
                .take(3)
                .chain(nb.iter().rev().take(3))
                .copied()
                .collect();
            let mut kept: Vec<String> = Vec::new();
            let mut after_chapter = false;
            for (i, l) in p.iter().enumerate() {
                if l.trim().is_empty() {
                    kept.push(String::new());
                    continue;
                }
                if chapter_key(l).is_some() {
                    kept.push(l.trim_end().to_string());
                    after_chapter = true;
                    continue;
                }
                let name_line = std::mem::take(&mut after_chapter);
                if is_page_number(l) || is_toc_line(l) {
                    continue;
                }
                if !name_line
                    && edge.contains(&i)
                    && edge_counts
                        .get(&line_key(l))
                        .is_some_and(|n| *n >= threshold)
                {
                    continue;
                }
                kept.push(l.trim_end().to_string());
            }
            kept
        })
        .collect()
}

/// Does this line look like a heading? Returns the markdown level.
fn heading_level(l: &str) -> Option<usize> {
    let t = l.trim();
    if t.len() < 3 || t.len() > 90 || t.ends_with(['.', ',', ';']) {
        return None;
    }
    if chapter_key(t).is_some() {
        return Some(2);
    }
    let letters: Vec<char> = t.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() >= 4
        && letters.iter().all(|c| c.is_uppercase())
        && t.split_whitespace().count() <= 10
        && !t.contains("  ")
    {
        return Some(3);
    }
    None
}

/// A short mixed-case line that stands alone before a new sentence, such as
/// "Sprayers" or "Natural Controls of Insects and Diseases": at most 8 words and 60
/// letters, capitalized, no sentence or list punctuation, not a figure or table
/// caption, and followed by a line of prose (a capital letter, at least 5 words). The caller
/// checks that the line before it ended a sentence.
pub fn is_mixed_case_heading(t: &str, next: Option<&str>) -> bool {
    let words = t.split_whitespace().count();
    let lower = t.to_ascii_lowercase();
    (1..=8).contains(&words)
        && t.len() <= 60
        && t.starts_with(|c: char| c.is_uppercase())
        && !t.ends_with(['.', ',', ';', ':', '?', '!', '-'])
        && !t.contains([',', ';', '(', '"', '“'])
        && t.chars().filter(|c| c.is_alphabetic()).count() >= 3
        && t.chars().any(|c| c.is_lowercase())
        && !["figure", "fig.", "table", "photo", "source", "note"]
            .iter()
            .any(|p| lower.starts_with(p))
        && bullet_text(t).is_none()
        // Prose follows a heading; a table cell is followed by another short cell.
        && next.is_some_and(|n| {
            n.starts_with(|c: char| c.is_uppercase()) && n.split_whitespace().count() >= 5
        })
}

/// Raw `pdftotext` output (pages split by `\x0c`) to markdown.
pub fn raw_to_markdown(raw: &str, opts: &MdOptions) -> String {
    pages_to_markdown_with(&clean_pages(raw), 1, opts)
}

/// Cleaned pages to markdown paragraphs with headings. A chapter heading that
/// repeats the current chapter (a running header) is dropped. The first short line
/// after a new chapter heading becomes a `###` heading: the chapter's name.
///
/// A `<!-- page N -->` block marks where each PDF page (1-based) starts. A paragraph
/// that runs across a page break stays whole and the marker follows it, so text is
/// always attributed to the page it starts on.
pub fn pages_to_markdown(pages: &[Vec<String>]) -> String {
    pages_to_markdown_with(pages, 1, &MdOptions::default())
}

/// Options for [`pages_to_markdown_with`].
#[derive(Debug, Default, Clone, Copy)]
pub struct MdOptions {
    /// Mark short mixed-case lines that stand alone as `###` headings
    /// ([`is_mixed_case_heading`]).
    pub mixed_case_headings: bool,
}

/// [`pages_to_markdown`] for pages that start at PDF page `first` (1-based).
pub fn pages_to_markdown_with(pages: &[Vec<String>], first: usize, opts: &MdOptions) -> String {
    let mut out = String::new();
    let mut para = String::new();
    // A page marker waiting for the paragraph in progress to end.
    let mut pending: Option<usize> = None;
    // Byte range of the last marker written, to replace it when nothing followed it.
    let mut last_marker: Option<(usize, usize)> = None;
    let mut push_marker = |out: &mut String, n: usize| {
        if let Some((start, end)) = last_marker
            && end == out.len()
        {
            out.truncate(start);
        }
        let start = out.len();
        out.push_str(&format!("{}\n\n", page_marker(n)));
        last_marker = Some((start, out.len()));
    };
    let mut flush = |para: &mut String, out: &mut String, pending: &mut Option<usize>| {
        let p = para.split_whitespace().collect::<Vec<_>>().join(" ");
        if !p.is_empty() {
            out.push_str(&p);
            out.push_str("\n\n");
        }
        para.clear();
        if let Some(n) = pending.take() {
            push_marker(out, n);
        }
    };
    let mut current_chapter: Option<String> = None;
    let mut want_name = false;
    for (pi, page) in pages.iter().enumerate() {
        if para.trim().is_empty() {
            para.clear();
            pending = None;
            flush(&mut para, &mut out, &mut Some(pi + first));
        } else {
            pending = Some(pi + first);
        }
        for (li, line) in page.iter().enumerate() {
            let t = line.trim();
            if t.is_empty() {
                flush(&mut para, &mut out, &mut pending);
                continue;
            }
            if let Some((key, heading, name)) = chapter_parts(t) {
                if current_chapter.as_deref() == Some(key.as_str()) {
                    continue;
                }
                flush(&mut para, &mut out, &mut pending);
                out.push_str(&format!("## {heading}\n\n"));
                match name {
                    Some(n) => {
                        out.push_str(&format!("### {n}\n\n"));
                        want_name = false;
                    }
                    None => want_name = true,
                }
                current_chapter = Some(key);
                continue;
            }
            if std::mem::take(&mut want_name)
                && t.len() <= 80
                && !t.ends_with(['.', ',', ';'])
                && t.split_whitespace().count() <= 12
            {
                flush(&mut para, &mut out, &mut pending);
                out.push_str(&format!("### {}\n\n", title_case_if_caps(t)));
                continue;
            }
            if opts.mixed_case_headings
                && (para.is_empty() || para.ends_with(['.', ':', '?', '!']))
                && is_mixed_case_heading(t, page.get(li + 1).map(|n| n.trim()))
            {
                flush(&mut para, &mut out, &mut pending);
                out.push_str(&format!("### {t}\n\n"));
                continue;
            }
            if let Some(level) = heading_level(t) {
                flush(&mut para, &mut out, &mut pending);
                out.push_str(&"#".repeat(level));
                out.push(' ');
                out.push_str(&title_case_if_caps(t));
                out.push_str("\n\n");
                continue;
            }
            if let Some(rest) = bullet_text(t) {
                flush(&mut para, &mut out, &mut pending);
                if !rest.is_empty() {
                    para.push_str("- ");
                    para.push_str(rest);
                }
                continue;
            }
            if para.ends_with('-')
                && !para.ends_with(" -")
                && t.starts_with(|c: char| c.is_lowercase())
            {
                para.pop();
                para.push_str(t);
            } else {
                if !para.is_empty() {
                    para.push(' ');
                }
                para.push_str(t);
            }
        }
        // A page break ends a paragraph only if the text ended a sentence.
        if para.ends_with(['.', ':', '?', '!']) {
            flush(&mut para, &mut out, &mut pending);
        }
    }
    flush(&mut para, &mut out, &mut pending);
    out
}

/// A bullet line: the text after the bullet glyph. Covers Unicode bullets, symbol
/// font glyphs in the private use area, and Wingdings bullets that `pdftotext`
/// prints as a lone `z` before a capitalized word.
fn bullet_text(t: &str) -> Option<&str> {
    let first = t.chars().next()?;
    if matches!(first, '•' | '▪' | '●' | '◦' | '■' | '□')
        || ('\u{f000}'..='\u{f0ff}').contains(&first)
    {
        return Some(t[first.len_utf8()..].trim());
    }
    if t == "z" {
        return Some("");
    }
    if let Some(rest) = t.strip_prefix("z ")
        && rest.starts_with(|c: char| c.is_uppercase())
    {
        return Some(rest.trim());
    }
    None
}

fn title_case_if_caps(t: &str) -> String {
    let letters: Vec<char> = t.chars().filter(|c| c.is_alphabetic()).collect();
    if !letters.iter().all(|c| c.is_uppercase()) {
        return t.to_string();
    }
    let mut out = String::new();
    for (i, w) in t.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let lw = w.to_lowercase();
        let small = [
            "and", "or", "of", "the", "a", "an", "in", "on", "for", "to", "with",
        ];
        if i > 0 && small.contains(&lw.as_str()) {
            out.push_str(&lw);
        } else {
            let mut cs = lw.chars();
            if let Some(f) = cs.next() {
                out.extend(f.to_uppercase());
                out.push_str(cs.as_str());
            }
        }
    }
    out
}

/// One chapter (or the front matter before the first chapter).
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub body: String,
}

/// Split markdown at `## Chapter N` / `## Appendix X` headings. A `###` heading right
/// after it is the chapter's name ("Chapter 2: Survival Medicine"). Sections with
/// almost no text (table of contents entries) are dropped, and a chapter that
/// appears again after it was kept is merged into the current section. Text before
/// the first chapter is kept as "Introduction" when it has real content.
pub fn split_chapters(md: &str) -> Vec<Section> {
    const MIN_BODY: usize = 300;
    let mut sections: Vec<Section> = Vec::new();
    let mut kept = std::collections::HashSet::new();
    let mut cur_key = String::from("introduction");
    let mut cur = Section {
        title: "Introduction".into(),
        body: String::new(),
    };
    let mut lines = md.lines().peekable();
    // The page marker in effect, so every section starts with the page it is on.
    let mut page: Option<&str> = None;
    while let Some(line) = lines.next() {
        if prepstick_library::chunk::page_marker(line).is_some() {
            page = Some(line.trim());
        }
        let key = line.strip_prefix("## ").and_then(chapter_key);
        let Some(key) = key else {
            cur.body.push_str(line);
            cur.body.push('\n');
            continue;
        };
        if kept.contains(&key) {
            cur.body.push_str(line);
            cur.body.push('\n');
            continue;
        }
        let heading = line.trim_start_matches("## ").trim().to_string();
        while lines.peek().is_some_and(|l| l.trim().is_empty()) {
            lines.next();
        }
        let mut name = heading.clone();
        let mut first = format!("# {heading}\n\n");
        if let Some(next) = lines.peek()
            && let Some(n) = next.strip_prefix("### ")
        {
            name = format!("{heading}: {}", n.trim());
            first = format!("# {name}\n\n");
            lines.next();
        }
        if let Some(m) = page {
            first.push_str(m);
            first.push_str("\n\n");
        }
        if text_len(&cur.body) > MIN_BODY {
            kept.insert(cur_key.clone());
            sections.push(cur);
        }
        cur_key = key;
        cur = Section {
            title: name,
            body: first,
        };
    }
    if text_len(&cur.body) > MIN_BODY {
        sections.push(cur);
    }
    sections
}

/// Length of a body without its page marker and heading lines. A table of contents
/// entry that lists a chapter's sections as headings has almost no text.
fn text_len(body: &str) -> usize {
    body.lines()
        .filter(|l| prepstick_library::chunk::page_marker(l).is_none() && !l.starts_with('#'))
        .map(|l| l.trim().len() + 1)
        .sum::<usize>()
        .saturating_sub(1)
}

/// The marker block for PDF page `n` (1-based).
pub fn page_marker(n: usize) -> String {
    format!("<!-- page {n} -->")
}

/// The first page marker in a body.
pub fn first_page(body: &str) -> Option<u32> {
    body.split("\n\n")
        .find_map(prepstick_library::chunk::page_marker)
}

/// Rewrite every page marker in `body` with `map` (for a PDF with pages cut out).
pub fn renumber_pages(body: &str, map: impl Fn(u32) -> u32) -> String {
    body.split("\n\n")
        .map(|b| match prepstick_library::chunk::page_marker(b) {
            Some(n) => page_marker(map(n) as usize),
            None => b.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Page count of a PDF (`pdfinfo`, poppler).
pub fn page_count(path: &Path) -> Result<u32> {
    let out = Command::new("pdfinfo")
        .arg(path)
        .output()
        .context("running pdfinfo (install poppler: brew install poppler)")?;
    if !out.status.success() {
        bail!("pdfinfo failed on {}", path.display());
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("Pages:").map(|v| v.trim().parse::<u32>()))
        .context("pdfinfo printed no page count")?
        .context("pdfinfo page count is not a number")
}

/// Pages removed before page `n` by the (sorted, inclusive) ranges in `cut`.
pub fn pages_cut_before(cut: &[(u32, u32)], n: u32) -> u32 {
    cut.iter()
        .filter(|(a, _)| *a < n)
        .map(|(a, b)| (*b).min(n - 1) - a + 1)
        .sum()
}

/// The PDF without the pages in `cut` (inclusive ranges), with `qpdf`. Build time
/// only; needed only for manuals with chapters left out.
pub fn cut_pages(path: &Path, total: u32, cut: &[(u32, u32)]) -> Result<Vec<u8>> {
    let mut keep: Vec<String> = Vec::new();
    let mut next = 1;
    for (a, b) in cut {
        if *a > next {
            keep.push(format!("{next}-{}", a - 1));
        }
        next = b + 1;
    }
    if next <= total {
        keep.push(format!("{next}-{total}"));
    }
    // Next to the cached download (build-time work folder), removed below.
    let out_path = path.with_extension("cut.pdf");
    let _ = std::fs::remove_file(&out_path);
    let out = Command::new("qpdf")
        .arg(path)
        .arg("--pages")
        .arg(path)
        .arg(keep.join(","))
        .arg("--")
        .arg(&out_path)
        .output()
        .context("running qpdf (install it: brew install qpdf)")?;
    // qpdf exits 3 for warnings with a good output file.
    if !(out.status.success() || out.status.code() == Some(3)) || !out_path.is_file() {
        bail!(
            "qpdf failed on {}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let cut_total = page_count(&out_path)?;
    let removed: u32 = cut.iter().map(|(a, b)| b - a + 1).sum();
    let bytes = std::fs::read(&out_path)?;
    std::fs::remove_file(&out_path)?;
    if cut_total != total - removed {
        bail!(
            "qpdf kept {cut_total} pages of {total}, expected {}",
            total - removed
        );
    }
    Ok(bytes)
}

/// Full pipeline for one PDF file.
pub fn pdf_to_markdown(path: &Path) -> Result<String> {
    // pdftotext prints U+FFFD for glyphs it cannot map. In the USDA canning guide
    // these are the spaces in table titles ("Recommended\u{FFFD}process\u{FFFD}time"),
    // which glued whole titles into one unsearchable word.
    let raw = pdftotext(path)?.replace('\u{FFFD}', " ");
    Ok(pages_to_markdown(&clean_pages(&raw)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/library/samples/manual-pdftotext.txt");
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn page_numbers() {
        for l in ["12", " iv ", "2-14", "A-3", "Page 7", "3 of 40"] {
            assert!(is_page_number(l), "{l}");
        }
        for l in ["Boil water", "2-14 boil", "FM 21-76"] {
            assert!(!is_page_number(l), "{l}");
        }
    }

    #[test]
    fn cleans_headers_footers_and_joins_lines() {
        let md = pages_to_markdown(&clean_pages(&sample()));
        // Running header, garbled running date, page numbers, and TOC leaders are gone.
        assert!(
            !md.contains("\nATP 3-50.21\n"),
            "running header kept:\n{md}"
        );
        assert!(md.matches("6HSWHPEHU").count() <= 1, "{md}");
        assert!(!md.contains("\n2-35\n"), "page number kept:\n{md}");
        assert!(!md.contains("....."), "{md}");
        // Chapter heading and its name; running "Chapter 2" headers dropped.
        assert!(
            md.contains("## Chapter 2\n\n### Survival Medicine\n"),
            "{md}"
        );
        assert_eq!(md.matches("## Chapter 2\n").count(), 1, "{md}");
        assert!(md.contains("### Hydration Considerations"), "{md}");
        // Wrapped lines joined into one paragraph.
        assert!(
            md.contains("Excluding the enemy, medical related problems arising from combat and isolation pose the greatest threat"),
            "{md}"
        );
        // Wingdings bullets become list items.
        assert!(md.contains("- Do not eat snow."), "{md}");
    }

    #[test]
    fn splits_chapters() {
        let md = pages_to_markdown(&clean_pages(&sample()));
        let s = split_chapters(&md);
        let titles: Vec<&str> = s.iter().map(|s| s.title.as_str()).collect();
        assert!(
            titles.contains(&"Chapter 2: Survival Medicine"),
            "{titles:?}"
        );
        assert!(titles.contains(&"Chapter 3: Water"), "{titles:?}");
        let ch2 = s.iter().find(|s| s.title.starts_with("Chapter 2")).unwrap();
        assert!(ch2.body.starts_with("# Chapter 2: Survival Medicine\n"));
        assert!(ch2.body.contains("cat holes"));
        assert!(!ch2.body.contains("Do not eat snow"));
        // Table of contents entries do not become sections.
        assert_eq!(
            titles.iter().filter(|t| t.starts_with("Chapter 2")).count(),
            1
        );
    }

    #[test]
    fn marks_pages_and_keeps_paragraphs_whole_across_breaks() {
        let pages = vec![
            vec!["First page text ends a sentence.".to_string()],
            vec!["This paragraph runs onto".to_string()],
            vec![
                "the next page and ends here.".to_string(),
                String::new(),
                "New one.".to_string(),
            ],
            vec![String::new()],
            vec!["Last page.".to_string()],
        ];
        let md = pages_to_markdown(&pages);
        assert_eq!(
            md,
            "<!-- page 1 -->\n\nFirst page text ends a sentence.\n\n<!-- page 2 -->\n\nThis paragraph runs onto the next page and ends here.\n\n<!-- page 3 -->\n\nNew one.\n\n<!-- page 5 -->\n\nLast page.\n\n"
        );
        assert_eq!(first_page(&md), Some(1));
        let r = renumber_pages(&md, |n| if n > 2 { n - 1 } else { n });
        assert!(r.contains("<!-- page 4 -->\n\nLast page."), "{r}");
    }

    #[test]
    fn every_chapter_starts_with_its_page() {
        let md = pages_to_markdown(&clean_pages(&sample()));
        for s in split_chapters(&md) {
            let second = s.body.split("\n\n").nth(1).unwrap_or("");
            assert!(
                prepstick_library::chunk::page_marker(second).is_some(),
                "{}: {second:?}",
                s.title
            );
        }
    }

    #[test]
    fn contents_entries_with_heading_lists_are_dropped() {
        let md = "## Chapter 7\n\n### Introduction\n\n### Role of Farmers\n\n### Mechanics\n\n### Factors Affecting Wind Erosion\n\n### How to Fight Wind Erosion\n\n### Where Does Wind Erosion Occur\n\n### Under What Conditions Does It Occur\n\n## Chapter 7\n\n### Soil Erosion by Wind\n\nWind lifts dry soil. ".to_string() + &"More text. ".repeat(40);
        let s = split_chapters(&md);
        assert_eq!(s.len(), 1, "{s:#?}");
        assert_eq!(s[0].title, "Chapter 7: Soil Erosion by Wind");
    }

    #[test]
    fn mixed_case_headings() {
        assert!(is_mixed_case_heading(
            "Sprayers",
            Some("Sprayers come in many sizes and designs")
        ));
        assert!(is_mixed_case_heading(
            "Natural Controls of Insects and Diseases",
            Some("The best defense against pests is healthy soil")
        ));
        for (t, next) in [
            ("Sprayers", Some("come in many sizes")),
            ("Cabbage", Some("Broccoli")),
            ("Sprayers", None),
            ("Figure 8-4: Types of Sprayers", Some("Shown")),
            ("Shown, from left, are sprayers", Some("A")),
            ("MULCHING", Some("Mulch")),
            (
                "The farmer must take steps to join hands with nature and",
                Some("Local"),
            ),
        ] {
            assert!(!is_mixed_case_heading(t, next), "{t}");
        }
        let pages = vec![vec![
            "Weeds compete for water.".to_string(),
            "Sprayers".to_string(),
            "Sprayers come in many sizes.".to_string(),
        ]];
        let on = pages_to_markdown_with(
            &pages,
            1,
            &MdOptions {
                mixed_case_headings: true,
            },
        );
        assert!(
            on.contains("water.\n\n### Sprayers\n\nSprayers come"),
            "{on}"
        );
        let off = pages_to_markdown(&pages);
        assert!(!off.contains("###"), "{off}");
    }

    #[test]
    fn counts_cut_pages() {
        let cut = [(5, 9), (20, 20)];
        assert_eq!(pages_cut_before(&cut, 4), 0);
        assert_eq!(pages_cut_before(&cut, 10), 5);
        assert_eq!(pages_cut_before(&cut, 21), 6);
    }

    #[test]
    fn bullets() {
        assert_eq!(bullet_text("• Boil water"), Some("Boil water"));
        assert_eq!(
            bullet_text("z Prevention. The act"),
            Some("Prevention. The act")
        );
        assert_eq!(bullet_text("z"), Some(""));
        assert_eq!(bullet_text("zebra"), None);
        assert_eq!(bullet_text("z is a letter"), None);
    }

    #[test]
    fn chapter_keys() {
        assert_eq!(chapter_key("Chapter 2").as_deref(), Some("chapter 2"));
        assert_eq!(chapter_key("CHAPTER 12").as_deref(), Some("chapter 12"));
        assert_eq!(chapter_key("Appendix A").as_deref(), Some("appendix a"));
        assert_eq!(chapter_key("Chapter 1 provides an overview"), None);
        assert_eq!(chapter_key("Appendix AB"), None);
        assert_eq!(
            chapter_parts("CHAPTER 2 - PSYCHOLOGY OF SURVIVAL"),
            Some((
                "chapter 2".into(),
                "Chapter 2".into(),
                Some("Psychology of Survival".into())
            ))
        );
        assert_eq!(chapter_key("CHAPTER 1 - INTRODUCTION.......... 5"), None);
        // The Peace Corps short form, with its name after the colon.
        assert_eq!(
            chapter_parts("Ch 1: Botany"),
            Some((
                "chapter 1".into(),
                "Chapter 1".into(),
                Some("Botany".into())
            ))
        );
        assert_eq!(
            chapter_parts("Ch. 5: Soil Preparation for Intensive Gardening"),
            Some((
                "chapter 5".into(),
                "Chapter 5".into(),
                Some("Soil Preparation for Intensive Gardening".into())
            ))
        );
        assert_eq!(chapter_key("CH 12: Water").as_deref(), Some("chapter 12"));
        // Not without the colon and a name: "Ch 1" in prose, or a bare "Ch. 5:".
        assert_eq!(chapter_key("Ch 1 shows the parts of a plant"), None);
        assert_eq!(chapter_key("Ch. 5:"), None);
        assert_eq!(chapter_key("Ch 5 Soil"), None);
        assert_eq!(chapter_key("Chap 5: Soil"), None);
        // A colon after the number separates a mixed-case name.
        assert_eq!(
            chapter_parts("Appendix A: Useful Information for Planting Vegetables"),
            Some((
                "appendix a".into(),
                "Appendix A".into(),
                Some("Useful Information for Planting Vegetables".into())
            ))
        );
        assert_eq!(
            chapter_key("Appendix 1: Resources").as_deref(),
            Some("appendix 1")
        );
        assert_eq!(chapter_key("Appendix 1").as_deref(), Some("appendix 1"));
        assert_eq!(chapter_key("Appendix 1 lists the tools"), None);
        assert_eq!(chapter_key("Appendix 123: Too long"), None);
    }
}
