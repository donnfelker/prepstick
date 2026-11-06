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
/// SURVIVAL"). Returns (key such as "chapter 2", heading such as "Chapter 2",
/// name if on the same line).
pub fn chapter_parts(l: &str) -> Option<(String, String, Option<String>)> {
    let t = l.trim();
    if is_toc_line(t) || t.len() > 100 {
        return None;
    }
    let mut w = t.splitn(3, char::is_whitespace);
    let kind = w.next()?;
    let num = w.next()?.trim_end_matches([':', '.']);
    let rest = w.next().map(str::trim).unwrap_or("");
    let lkind = kind.to_ascii_lowercase();
    let ok_num = match lkind.as_str() {
        "chapter" => !num.is_empty() && num.len() <= 3 && num.chars().all(|c| c.is_ascii_digit()),
        "appendix" | "annex" => num.len() == 1 && num.chars().all(|c| c.is_ascii_alphabetic()),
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
        let separated = rest.len() != r.len();
        let caps = r
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_uppercase());
        if r.is_empty() || !(separated || caps) || r.ends_with('.') {
            return None;
        }
        Some(title_case_if_caps(r))
    };
    let heading = format!("{} {}", sentence_word(kind), num.to_ascii_uppercase());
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

/// Cleaned pages to markdown paragraphs with headings. A chapter heading that
/// repeats the current chapter (a running header) is dropped. The first short line
/// after a new chapter heading becomes a `###` heading: the chapter's name.
pub fn pages_to_markdown(pages: &[Vec<String>]) -> String {
    let mut out = String::new();
    let mut para = String::new();
    let flush = |para: &mut String, out: &mut String| {
        let p = para.split_whitespace().collect::<Vec<_>>().join(" ");
        if !p.is_empty() {
            out.push_str(&p);
            out.push_str("\n\n");
        }
        para.clear();
    };
    let mut current_chapter: Option<String> = None;
    let mut want_name = false;
    for page in pages {
        for line in page {
            let t = line.trim();
            if t.is_empty() {
                flush(&mut para, &mut out);
                continue;
            }
            if let Some((key, heading, name)) = chapter_parts(t) {
                if current_chapter.as_deref() == Some(key.as_str()) {
                    continue;
                }
                flush(&mut para, &mut out);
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
                flush(&mut para, &mut out);
                out.push_str(&format!("### {}\n\n", title_case_if_caps(t)));
                continue;
            }
            if let Some(level) = heading_level(t) {
                flush(&mut para, &mut out);
                out.push_str(&"#".repeat(level));
                out.push(' ');
                out.push_str(&title_case_if_caps(t));
                out.push_str("\n\n");
                continue;
            }
            if let Some(rest) = bullet_text(t) {
                flush(&mut para, &mut out);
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
            flush(&mut para, &mut out);
        }
    }
    flush(&mut para, &mut out);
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
    while let Some(line) = lines.next() {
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
        if cur.body.trim().len() > MIN_BODY {
            kept.insert(cur_key.clone());
            sections.push(cur);
        }
        cur_key = key;
        cur = Section {
            title: name,
            body: first,
        };
    }
    if cur.body.trim().len() > MIN_BODY {
        sections.push(cur);
    }
    sections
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
    }
}
