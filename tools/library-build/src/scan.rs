//! Repairs for a scanned book's OCR text layer, and the chapter split of a book of
//! signed chapters. Used for USDA AIB 409, Growing Your Own Vegetables (1977): its
//! text layer is good except for fractions, which the OCR read as letters ("V2" for
//! 1/2, "Vs" for 1/8), and its tables, whose columns `pdftotext` prints one after
//! another so a row's values come apart.
//!
//! Every repair was checked against the page images on 2026-12-19
//! (`docs/decisions/2026-12-19-aib409-ocr-repairs.md`):
//!
//! - [`fix_fractions`]: the forms that meant the same fraction everywhere they were
//!   checked, in any text.
//! - [`crate::sources::Ocr::fixes`]: exact replacements for forms that stand for
//!   different fractions in different places, each required to match exactly once.
//! - [`Table`]: tables transcribed from the page images, one line per row, in place
//!   of the scrambled columns.

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::pdf::{self, MdOptions, Section};
use crate::sources::Ocr;

/// A table transcribed from a page image (`data/aib409-tables.json`).
#[derive(Debug, Deserialize)]
pub struct Table {
    /// PDF page (1-based).
    pub page: usize,
    /// First line of the table in the text layer.
    pub start: String,
    /// Last line of the table in the text layer; `None` for the rest of the page.
    pub end: Option<String>,
    /// Page number printed in the book, for the record.
    #[allow(dead_code)]
    pub printed_page: u32,
    /// Table title in capitals, so it becomes a heading.
    pub title: String,
    /// One sentence on what the columns hold.
    pub note: String,
    /// One line per row, written out as a sentence.
    pub rows: Vec<String>,
}

pub fn parse_tables(json: &str) -> Result<Vec<Table>> {
    serde_json::from_str(json).context("parsing the transcribed tables")
}

/// Apply every repair in `ocr` to raw `pdftotext` output (pages split by `\x0c`).
pub fn repair(raw: &str, ocr: &Ocr) -> Result<String> {
    let mut pages: Vec<String> = raw.split('\x0c').map(str::to_string).collect();
    for t in parse_tables(ocr.tables_json)? {
        let page = pages
            .get_mut(t.page - 1)
            .with_context(|| format!("table {:?}: no page {}", t.title, t.page))?;
        *page = replace_table(page, &t)?;
    }
    let mut text = pages.join("\x0c");
    for (from, to) in ocr.fixes {
        let n = text.matches(from).count();
        if n != 1 {
            bail!("OCR fix {from:?} matches {n} times, not once");
        }
        text = text.replacen(from, to, 1);
    }
    Ok(fix_fractions(&text))
}

/// Replace the lines of table `t` on `page` with its transcription. Each row is a
/// bullet line, so it stays a line of its own in the markdown.
fn replace_table(page: &str, t: &Table) -> Result<String> {
    let lines: Vec<&str> = page.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.trim() == t.start)
        .with_context(|| {
            format!(
                "table {:?}: no line {:?} on page {}",
                t.title, t.start, t.page
            )
        })?;
    let end = match &t.end {
        Some(e) => {
            start
                + lines[start..]
                    .iter()
                    .position(|l| l.trim() == e)
                    .with_context(|| {
                        format!("table {:?}: no line {e:?} on page {}", t.title, t.page)
                    })?
        }
        // To the end of the page, keeping its printed page number.
        None => lines.len() - 1,
    };
    let mut out: Vec<String> = lines[..start].iter().map(|l| l.to_string()).collect();
    out.push(String::new());
    out.push(t.title.clone());
    out.push(String::new());
    out.push(t.note.clone());
    out.push(String::new());
    for r in &t.rows {
        out.push(format!("• {r}"));
    }
    out.push(String::new());
    out.extend(lines[end + 1..].iter().map(|l| l.to_string()));
    Ok(out.join("\n"))
}

/// Fraction forms that meant the same fraction everywhere they were checked:
/// "V2" is 1/2 and "V4" is 1/4 (also after a whole number: "2V2" is 2 1/2), "Vs" is
/// 1/8, "iy2" and "II/2" are 1 1/2, and "pet" after a number is "pct". Other forms
/// ("Vi", "VA", "y4", "%") are fixed one place at a time.
pub fn fix_fractions(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_number = false;
    let mut token = String::new();
    let flush = |token: &mut String, out: &mut String, prev_number: &mut bool| {
        if token.is_empty() {
            return;
        }
        let fixed = fix_token(token, *prev_number);
        *prev_number = token.chars().all(|c| c.is_ascii_digit());
        out.push_str(&fixed);
        token.clear();
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '/' {
            token.push(c);
        } else {
            flush(&mut token, &mut out, &mut prev_number);
            if !c.is_whitespace() {
                prev_number = false;
            }
            out.push(c);
        }
    }
    flush(&mut token, &mut out, &mut prev_number);
    out
}

fn fix_token(t: &str, after_number: bool) -> String {
    match t {
        "Vs" => return "1/8".into(),
        "iy2" | "II/2" => return "1 1/2".into(),
        "pet" if after_number => return "pct".into(),
        _ => {}
    }
    for (form, frac) in [("V2", "1/2"), ("V4", "1/4")] {
        if let Some(whole) = t.strip_suffix(form)
            && whole.chars().all(|c| c.is_ascii_digit())
        {
            return if whole.is_empty() {
                frac.into()
            } else {
                format!("{whole} {frac}")
            };
        }
    }
    t.to_string()
}

/// A chapter start: the page, its title, its author, and how many of the page's
/// first non-blank lines (title and byline) it used.
#[derive(Debug, PartialEq)]
pub struct Byline {
    /// 0-based page.
    pub page: usize,
    pub title: String,
    pub author: String,
    /// Non-blank lines at the top of the page that were the title and byline.
    pub lines: usize,
    /// Capitalized lines between the title and the byline ("ASPARAGUS"), kept as
    /// headings in the text.
    pub subheads: Vec<String>,
}

/// Find chapters that open a page with one to three title lines and a "by <Name>"
/// line (the OCR often reads "by" as "hy"). A byline that ends with "and" or a comma
/// continues on the next line.
pub fn find_bylines(pages: &[&str]) -> Vec<Byline> {
    let mut out = Vec::new();
    for (pi, p) in pages.iter().enumerate() {
        let nb: Vec<&str> = p.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        for (j, l) in nb.iter().enumerate().take(6) {
            let Some(name) = l.strip_prefix("by ").or_else(|| l.strip_prefix("hy ")) else {
                continue;
            };
            if j == 0 || !name.starts_with(|c: char| c.is_uppercase()) {
                break;
            }
            let mut author = name.trim().to_string();
            let mut used = j + 1;
            if (author.ends_with(" and") || author.ends_with(','))
                && let Some(next) = nb.get(j + 1)
            {
                author = format!("{author} {next}");
                used += 1;
            }
            let mut title_parts: Vec<&str> = Vec::new();
            let mut subheads = Vec::new();
            for t in &nb[..j] {
                let letters: Vec<char> = t.chars().filter(|c| c.is_alphabetic()).collect();
                if title_parts.is_empty() || !letters.iter().all(|c| c.is_uppercase()) {
                    title_parts.push(t);
                } else {
                    subheads.push(t.to_string());
                }
            }
            let mut title = String::new();
            for part in title_parts {
                if !title.is_empty() && !title.ends_with('—') {
                    title.push(' ');
                }
                title.push_str(part);
            }
            out.push(Byline {
                page: pi,
                title,
                author,
                lines: used,
                subheads,
            });
            break;
        }
    }
    out
}

/// One article per signed chapter: the title, the byline as a line of text, and the
/// chapter's pages. Pages before the first chapter (cover, contents) are left out.
pub fn byline_sections(raw: &str, opts: &MdOptions) -> Result<Vec<Section>> {
    let pages: Vec<&str> = raw.split('\x0c').collect();
    let found = find_bylines(&pages);
    if found.is_empty() {
        bail!("no chapter bylines found");
    }
    // Take each chapter's title and byline off its first page.
    let mut edited: Vec<String> = pages.iter().map(|p| p.to_string()).collect();
    for b in &found {
        let mut left = b.lines;
        let mut kept: Vec<String> = Vec::new();
        for l in pages[b.page].lines() {
            if left > 0 && !l.trim().is_empty() {
                left -= 1;
                continue;
            }
            kept.push(l.to_string());
        }
        let heads: Vec<String> = b.subheads.clone();
        edited[b.page] = heads.into_iter().chain(kept).collect::<Vec<_>>().join("\n");
    }
    let cleaned = pdf::clean_pages(&edited.join("\x0c"));
    let mut out = Vec::new();
    for (i, b) in found.iter().enumerate() {
        let end = found.get(i + 1).map_or(cleaned.len(), |n| n.page);
        let md = pdf::pages_to_markdown_with(&cleaned[b.page..end], b.page + 1, opts);
        let (marker, rest) = md.split_once("\n\n").unwrap_or((md.as_str(), ""));
        out.push(Section {
            title: b.title.clone(),
            body: format!("# {}\n\n{marker}\n\nBy {}.\n\n{rest}", b.title, b.author),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractions() {
        assert_eq!(fix_fractions("V2 lb."), "1/2 lb.");
        assert_eq!(
            fix_fractions("* 40-50 pi. or V4 oz."),
            "* 40-50 pi. or 1/4 oz."
        );
        assert_eq!(
            fix_fractions("2V2 to 3 feet, 1-1V2"),
            "2 1/2 to 3 feet, 1-1 1/2"
        );
        assert_eq!(fix_fractions("V4-V2 inch"), "1/4-1/2 inch");
        assert_eq!(fix_fractions("about Vs inch"), "about 1/8 inch");
        assert_eq!(
            fix_fractions("1 to iy2 pounds, II/2 inches"),
            "1 to 1 1/2 pounds, 1 1/2 inches"
        );
        assert_eq!(
            fix_fractions("(80 to 90 pet), 10 pet potash"),
            "(80 to 90 pct), 10 pct potash"
        );
        // Left alone: words, other forms, and a pet that is a pet.
        for s in [
            "IV2",
            "V2a",
            "a pet rabbit",
            "Vi inch",
            "VA oz.",
            "y4-inch",
            "% inch",
            "V8",
        ] {
            assert_eq!(fix_fractions(s), s);
        }
    }

    #[test]
    fn tables_replace_their_lines() {
        let t = Table {
            page: 1,
            start: "Planting Guide".into(),
            end: Some("Photo credit".into()),
            printed_page: 1,
            title: "PLANTING GUIDE".into(),
            note: "What the columns hold.".into(),
            rows: vec!["Beans: 1 inch deep.".into(), "Peas: 2 inches deep.".into()],
        };
        let page = "Text before.\nPlanting Guide\nBeans\nPeas\n1\n2\nPhoto credit\nText after.";
        let out = replace_table(page, &t).unwrap();
        assert_eq!(
            out,
            "Text before.\n\nPLANTING GUIDE\n\nWhat the columns hold.\n\n• Beans: 1 inch deep.\n• Peas: 2 inches deep.\n\nText after."
        );
        let md = pdf::pages_to_markdown(&pdf::clean_pages(&out));
        assert!(md.contains("### Planting Guide\n\nWhat the columns hold.\n\n- Beans: 1 inch deep.\n\n- Peas: 2 inches deep.\n\nText after."), "{md}");
        let missing = Table {
            start: "Nope".into(),
            ..t
        };
        assert!(replace_table(page, &missing).is_err());
    }

    #[test]
    fn the_shipped_tables_parse() {
        let tables = parse_tables(crate::sources::AIB_409_OCR.tables_json).unwrap();
        assert_eq!(
            tables.iter().map(|t| t.page).collect::<Vec<_>>(),
            [6, 25, 75, 92]
        );
        assert_eq!(tables.iter().map(|t| t.rows.len()).sum::<usize>(), 108);
        for t in &tables {
            assert!(
                t.title
                    .chars()
                    .filter(|c| c.is_alphabetic())
                    .all(|c| c.is_uppercase())
            );
            for r in &t.rows {
                // Every OCR fraction form is gone from the transcription.
                assert_eq!(fix_fractions(r), *r, "{r}");
                assert!(!r.contains(" pi.") && r.ends_with('.'), "{r}");
            }
        }
    }

    #[test]
    fn exact_fixes_must_match_once() {
        let ocr = Ocr {
            fixes: &[("Vi inch", "1/4 inch")],
            tables_json: "[]",
        };
        assert_eq!(
            repair("sow Vi inch deep", &ocr).unwrap(),
            "sow 1/4 inch deep"
        );
        assert!(repair("no match here", &ocr).is_err());
        assert!(repair("Vi inch and Vi inch", &ocr).is_err());
    }

    #[test]
    fn bylines() {
        let pages = [
            "Contents\nPlanning 102\n",
            "Planning Your Vegetable Garden—\nPlots, Pyramids, and Planters\nby George and Katy Abraham\nIf you are fortunate enough to have\nplenty of space.\n",
            "tion by several diseases and attack\nby insects that can damage\n",
            "Asparagus Starts Up Slow;\nRhubarb Takes Its Time\nASPARAGUS\nhy Stephen A. Garrison and\nJ. Howard Ellison\nThe cultivated asparagus plant.\n",
            "By 1828 \"sugar corn\" was listed.\n",
        ];
        let b = find_bylines(&pages);
        assert_eq!(b.len(), 2, "{b:?}");
        assert_eq!(b[0].page, 1);
        assert_eq!(
            b[0].title,
            "Planning Your Vegetable Garden—Plots, Pyramids, and Planters"
        );
        assert_eq!(b[0].author, "George and Katy Abraham");
        assert_eq!(b[0].lines, 3);
        assert_eq!(
            b[1].title,
            "Asparagus Starts Up Slow; Rhubarb Takes Its Time"
        );
        assert_eq!(b[1].author, "Stephen A. Garrison and J. Howard Ellison");
        assert_eq!(b[1].subheads, ["ASPARAGUS"]);
        assert_eq!(b[1].lines, 5);

        let s = byline_sections(&pages.join("\x0c"), &MdOptions::default()).unwrap();
        assert_eq!(s.len(), 2);
        assert!(
            s[0].body.starts_with("# Planning Your Vegetable Garden—Plots, Pyramids, and Planters\n\n<!-- page 2 -->\n\nBy George and Katy Abraham.\n\nIf you are fortunate"),
            "{}",
            s[0].body
        );
        // The next page belongs to the first chapter; the contents page is left out.
        assert!(s[0].body.contains("<!-- page 3 -->"), "{}", s[0].body);
        assert!(!s[0].body.contains("Contents"));
        assert!(s[1].body.contains("### Asparagus"), "{}", s[1].body);
        assert!(s[1].body.contains("<!-- page 5 -->"), "{}", s[1].body);
    }
}
