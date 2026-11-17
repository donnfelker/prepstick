//! `library-build fetch gutenberg`: the optional self-reliance pack, from books on
//! farming, gardening, food storage, trades, woodcraft, animal care, beekeeping, soap,
//! and household skills published before 1931 (public domain in the United States).
//!
//! The source list is `data/self-reliance-books.json`: one license record per book
//! (title, author, year of the edition, topic, Project Gutenberg id; the source URL is
//! built from the id). Texts are read from the Project Gutenberg mirror at
//! gutenberg.pglaf.org (`<mirror>/<id>/pg<id>.txt`), one request at a time through the
//! cached [`Http`] client, so a re-run reads the cache.
//!
//! What the fetcher does to each book (rules: `docs/decisions/2026-11-16-self-reliance-book-pack.md`):
//!
//! 1. Keeps only the text between the `*** START OF` and `*** END OF` lines, which
//!    drops the Project Gutenberg header, footer, and license. Paragraphs inside the
//!    text that name Project Gutenberg, its proofreaders, or its files go too
//!    (transcriber credits and notes), and a book whose text still names it is
//!    refused. Paragraph 1.E.2 of their license allows this for texts not protected
//!    by US copyright, as long as the phrase "Project Gutenberg" is not on the work.
//! 2. Splits the book into articles at its chapter (or capitalized section) headings,
//!    leaving out the contents, the index, and lists of illustrations.
//! 3. Leaves out sections whose heading is about disease, medicine, poisons, spraying,
//!    explosives, or firearms ([`SECTION_HAZARDS`]), and paragraphs that name a poison,
//!    drug, or explosive ([`PARAGRAPH_HAZARDS`]). Old remedies and pesticides (arsenic,
//!    Paris green, mercury) are the main dangerous methods in these books. The same
//!    heading rules apply to subheadings inside a chapter, and a book's
//!    `drop_sections` names sections whose method current guidance rejects (oven and
//!    cold-pack canning).
//! 4. Refuses a text whose SHA-256 differs from the one recorded when it was reviewed.
//!
//! Every article is titled "<book> (<year>): <chapter>", carries the book's credit
//! line, and is in the `self-reliance` pack, which the library marks as historical
//! (`prepstick_library::HISTORICAL_PACKS`).

use std::collections::{BTreeMap, HashSet};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use sha2::{Digest, Sha256};

use crate::http::Http;
use crate::pack::{NewArticle, PackWriter, slugify};

/// The source list, built into the tool so a build always uses the reviewed list.
pub const BOOKS_JSON: &str = include_str!("../data/self-reliance-books.json");

/// Plain-text books on the PGLAF mirror (the main site asks robots to use mirrors).
pub const MIRROR: &str = "https://gutenberg.pglaf.org/cache/epub";

/// The pack these books go in (`prepstick_library::hybrid::HISTORICAL_PACKS`).
pub const PACK: &str = "self-reliance";
pub const PACK_NAME: &str = "Self-Reliance Books";

/// Books must be published before 1931 (US public domain as of 2026).
pub const LAST_YEAR: u16 = 1930;

/// Browse categories, in the order of the plan.
pub const TOPICS: &[&str] = &[
    "Farming",
    "Gardening",
    "Food storage",
    "Carpentry",
    "Masonry",
    "Blacksmithing",
    "Knots",
    "Woodcraft",
    "Animal care",
    "Beekeeping",
    "Soap",
    "Household",
];

/// A section or subsection whose heading holds one of these words is left out (whole
/// words, lowercase; a word ending in `*` matches any word starting with it; an entry
/// of two words matches them next to each other).
pub const SECTION_HAZARDS: &[&str] = &[
    "cold pack",
    "disease*",
    "ailment*",
    "remed*",
    "medic*",
    "sick*",
    "illness*",
    "antidote*",
    "accident*",
    "wound*",
    "health*",
    "hygien*",
    "infant*",
    "children",
    "nursing",
    "invalid*",
    "fever*",
    "physician*",
    "doctor*",
    "veterinar*",
    "surgery",
    "surgical",
    "poison*",
    "insecticide*",
    "fungicide*",
    "spray*",
    "dynamite",
    "explosive*",
    "blasting",
    "gunpowder",
    "firearm*",
    "rifle*",
    "shotgun*",
    "cartridge*",
    "ammunition",
];

/// A paragraph that holds one of these phrases is left out (whole words, lowercase).
pub const PARAGRAPH_HAZARDS: &[&str] = &[
    "arsenic",
    "arsenical",
    "arsenate",
    "arsenite",
    "paris green",
    "london purple",
    "hellebore",
    "strychnine",
    "corrosive sublimate",
    "bichloride",
    "mercury",
    "mercurial",
    "calomel",
    "cyanide",
    "prussic",
    "hydrocyanic",
    "bisulphide of carbon",
    "carbon bisulphide",
    "carbon bisulfide",
    "carbon disulphide",
    "carbon disulfide",
    "white lead",
    "red lead",
    "sugar of lead",
    "lead acetate",
    "formalin",
    "formaldehyde",
    "salicylic",
    "boracic",
    "boric acid",
    "preserving powder",
    "canning powder",
    "laudanum",
    "opium",
    "morphine",
    "chloroform",
    "tincture",
    "drachm",
    "drachms",
    "physic",
    "dynamite",
    "gunpowder",
    "nitroglycerin",
    "nitroglycerine",
    "blasting powder",
    "asbestos",
];

/// Articles are cut to about this size: shorter sections are joined to the next one.
const MIN_ARTICLE_CHARS: usize = 2_500;
/// Longer sections are split into parts at paragraph boundaries.
const MAX_ARTICLE_CHARS: usize = 30_000;

#[derive(Debug, Clone, Deserialize)]
pub struct BookList {
    pub version: u32,
    pub books: Vec<Book>,
    #[serde(default)]
    pub left_out: Vec<LeftOut>,
}

/// One book's license record.
#[derive(Debug, Clone, Deserialize)]
pub struct Book {
    pub gutenberg_id: u32,
    pub title: String,
    /// Shorter title for article titles (default: `title`).
    #[serde(default)]
    pub short: Option<String>,
    pub author: String,
    /// Year the transcribed edition was published.
    pub year: u16,
    /// Browse category, one of [`TOPICS`].
    pub topic: String,
    /// Headings of sections or subsections to leave out of this book (case does not
    /// matter): methods current guidance rejects that no hazard word catches, such
    /// as oven canning.
    #[serde(default)]
    pub drop_sections: Vec<String>,
    /// SHA-256 of the text as reviewed. A text that differs is not used, so a changed
    /// upstream file cannot ship text nobody reviewed (`fetch gutenberg --record-hashes`
    /// prints the hashes of the texts read).
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LeftOut {
    pub gutenberg_id: u32,
    pub title: String,
    pub why: String,
}

impl Book {
    pub fn short_title(&self) -> &str {
        self.short.as_deref().unwrap_or(&self.title)
    }

    /// Where the text is read from.
    pub fn text_url(&self) -> String {
        format!("{MIRROR}/{0}/pg{0}.txt", self.gutenberg_id)
    }

    /// The book's page, the article `source_url`.
    pub fn source_url(&self) -> String {
        format!("https://www.gutenberg.org/ebooks/{}", self.gutenberg_id)
    }

    /// The credit line shown with every citation and in LICENSES.md.
    pub fn credit(&self) -> String {
        format!(
            "Historical book: {}, by {}, {}. Public domain in the United States (published before 1931).",
            self.title, self.author, self.year
        )
    }
}

/// Parse and check the source list.
pub fn parse_list(json: &str) -> Result<BookList> {
    let list: BookList = serde_json::from_str(json).context("parsing the book list")?;
    if list.version != 1 {
        bail!("book list version {} is not 1", list.version);
    }
    let mut ids = HashSet::new();
    let left: HashSet<u32> = list.left_out.iter().map(|l| l.gutenberg_id).collect();
    for b in &list.books {
        if !ids.insert(b.gutenberg_id) {
            bail!("book {} is listed twice", b.gutenberg_id);
        }
        if left.contains(&b.gutenberg_id) {
            bail!("book {} is both listed and left out", b.gutenberg_id);
        }
        if b.year > LAST_YEAR || b.year < 1500 {
            bail!(
                "book {} ({}) is from {}; the pack takes books published before {}",
                b.gutenberg_id,
                b.title,
                b.year,
                LAST_YEAR + 1
            );
        }
        if let Some(h) = &b.sha256
            && (h.len() != 64 || !h.chars().all(|c| c.is_ascii_hexdigit()))
        {
            bail!("book {} has a bad sha256 {h:?}", b.gutenberg_id);
        }
        if !TOPICS.contains(&b.topic.as_str()) {
            bail!("book {} has unknown topic {:?}", b.gutenberg_id, b.topic);
        }
        for s in [&b.title, &b.author, &b.short_title().to_string()] {
            if names_gutenberg(s) || s.trim().is_empty() {
                bail!("book {}: bad title or author {s:?}", b.gutenberg_id);
            }
        }
    }
    Ok(list)
}

/// What the fetch left out, for the report.
#[derive(Debug, Default)]
pub struct Dropped {
    /// (book id, section heading, matched word)
    pub sections: Vec<(u32, String, String)>,
    /// Paragraphs left out per matched phrase.
    pub paragraphs: BTreeMap<String, usize>,
    /// Paragraphs about Project Gutenberg (credits, notes) taken out.
    pub notices: usize,
}

/// Fetch every listed book into the pack. A book whose text does not match its
/// recorded `sha256` (or has none) is skipped. With `record_hashes`, every text's hash
/// is printed as a `"sha256"` entry to paste into the source list after review.
pub fn fetch(http: &mut Http, w: &mut PackWriter, record_hashes: bool) -> Result<()> {
    let list = parse_list(BOOKS_JSON)?;
    let mut dropped = Dropped::default();
    let mut books = 0;
    for b in &list.books {
        let bytes = match http.get_bytes(&b.text_url()) {
            Ok(t) => t,
            Err(e) => {
                w.skipped.push((b.text_url(), format!("{e:#}")));
                continue;
            }
        };
        let hash = hex::encode(Sha256::digest(&bytes));
        if record_hashes {
            println!("gutenberg: hash {} \"sha256\": \"{hash}\"", b.gutenberg_id);
        }
        match &b.sha256 {
            Some(h) if h.eq_ignore_ascii_case(&hash) => {}
            Some(h) => {
                w.skipped.push((
                    b.text_url(),
                    format!("text changed since review: sha256 {hash}, recorded {h}"),
                ));
                continue;
            }
            None => {
                w.skipped.push((b.text_url(), "no recorded sha256".into()));
                continue;
            }
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let articles = book_articles(b, &text, &mut dropped)
            .with_context(|| format!("book {} ({})", b.gutenberg_id, b.title))?;
        let n = articles.len();
        for a in articles {
            w.write(a)?;
        }
        books += 1;
        println!(
            "gutenberg: {} {} ({}): {n} articles",
            b.gutenberg_id,
            b.short_title(),
            b.year
        );
    }
    println!(
        "gutenberg: {books} of {} books; left out {} sections and {} paragraphs; took out {} Project Gutenberg notices",
        list.books.len(),
        dropped.sections.len(),
        dropped.paragraphs.values().sum::<usize>(),
        dropped.notices
    );
    for l in &list.left_out {
        println!(
            "  book left out: {} {} ({})",
            l.gutenberg_id, l.title, l.why
        );
    }
    for (id, heading, word) in &dropped.sections {
        println!("  left out section ({word}): {id} {heading}");
    }
    for (word, n) in &dropped.paragraphs {
        println!("  left out paragraphs naming {word}: {n}");
    }
    Ok(())
}

/// The articles of one book.
pub fn book_articles(b: &Book, text: &str, dropped: &mut Dropped) -> Result<Vec<NewArticle>> {
    let body = strip_license(text)?;
    let paras = clean_paragraphs(&body, dropped);
    let sections = split_sections(paras);
    let mut kept = Vec::new();
    for s in sections {
        if let Some(why) = s.heading.as_deref().and_then(|h| heading_hazard(b, h)) {
            dropped.sections.push((
                b.gutenberg_id,
                s.heading.clone().unwrap_or_default(),
                why.to_string(),
            ));
            continue;
        }
        let mut s = s;
        s.paras = drop_hazard_subsections(b, std::mem::take(&mut s.paras), dropped);
        s.paras.retain(|p| match paragraph_hazard(p) {
            Some(word) => {
                *dropped.paragraphs.entry(word.to_string()).or_default() += 1;
                false
            }
            None => true,
        });
        if !s.paras.is_empty() {
            kept.push(s);
        }
    }
    let groups = group_sections(kept);
    if groups.is_empty() {
        bail!("no text left");
    }
    let mut out = Vec::new();
    for (i, g) in groups.into_iter().enumerate() {
        let title = format!("{} ({}): {}", b.short_title(), b.year, g.title);
        let body = format!("# {title}\n\n{}", g.body);
        if names_gutenberg(&body) {
            bail!("the text still names Project Gutenberg after cleaning");
        }
        out.push(NewArticle {
            slug: format!(
                "{}-{}-{:03}",
                b.gutenberg_id,
                slugify(b.short_title(), 50),
                i + 1
            ),
            title,
            source_url: b.source_url(),
            license: "public-domain".into(),
            credit: Some(b.credit()),
            category: Some(b.topic.clone()),
            weight: None,
            original: None,
            body,
        });
    }
    Ok(out)
}

/// Why a section or subsection heading is left out: a [`SECTION_HAZARDS`] entry, or
/// `drop_sections` when the book's list names it.
fn heading_hazard(b: &Book, heading: &str) -> Option<&'static str> {
    if b.drop_sections
        .iter()
        .any(|d| d.trim().eq_ignore_ascii_case(heading.trim()))
    {
        return Some("drop_sections");
    }
    section_hazard(heading)
}

/// Leave out every `## ` subsection (the subheading and its paragraphs, up to the next
/// subheading) whose heading [`heading_hazard`] matches.
fn drop_hazard_subsections(b: &Book, paras: Vec<String>, dropped: &mut Dropped) -> Vec<String> {
    let mut out = Vec::with_capacity(paras.len());
    let mut skipping = false;
    for p in paras {
        if let Some(h) = p.strip_prefix("## ") {
            skipping = match heading_hazard(b, h) {
                Some(why) => {
                    dropped
                        .sections
                        .push((b.gutenberg_id, h.to_string(), why.to_string()));
                    true
                }
                None => false,
            };
        }
        if !skipping {
            out.push(p);
        }
    }
    out
}

/// The text between the `*** START OF ... ***` and `*** END OF ... ***` lines.
pub fn strip_license(text: &str) -> Result<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.lines().collect();
    let marker = |l: &str, what: &str| {
        let t = l.trim().to_ascii_uppercase();
        t.starts_with("***") && t.contains(what) && t.contains("GUTENBERG")
    };
    let start = lines
        .iter()
        .position(|l| marker(l, "START OF"))
        .context("no *** START OF line")?;
    let end = lines
        .iter()
        .rposition(|l| marker(l, "END OF"))
        .context("no *** END OF line")?;
    if end <= start {
        bail!("the END line comes before the START line");
    }
    Ok(lines[start + 1..end].join("\n"))
}

/// Does `s` name Project Gutenberg or its proofreaders?
pub fn names_gutenberg(s: &str) -> bool {
    let l = s.to_lowercase();
    l.contains("gutenberg") || l.contains("pgdp") || l.contains("distributed proofread")
}

/// One block of text between blank lines, with whether it keeps its line breaks.
#[derive(Debug, Clone, PartialEq)]
struct Para {
    text: String,
    /// The first line started with spaces (a quote, a table, a note's body).
    indented: bool,
    /// A table or list: lines kept as they are.
    pre: bool,
}

/// Split into paragraphs, take out notices about the transcription, and turn
/// illustration markers into plain "Figure:" captions.
fn clean_paragraphs(body: &str, dropped: &mut Dropped) -> Vec<Para> {
    let mut raw: Vec<Vec<&str>> = vec![Vec::new()];
    for l in body.lines() {
        if l.trim().is_empty() {
            if !raw.last().is_some_and(|p| p.is_empty()) {
                raw.push(Vec::new());
            }
        } else {
            raw.last_mut().expect("never empty").push(l);
        }
    }
    let mut out: Vec<Para> = Vec::new();
    let mut in_note = false;
    let total = raw.len();
    for (n, lines) in raw.into_iter().enumerate() {
        if lines.is_empty() {
            continue;
        }
        let indented = lines[0].starts_with(' ') || lines[0].starts_with('\t');
        let joined = lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
        let lower = joined.to_lowercase();
        let note_start = lower.starts_with("transcriber")
            || lower.starts_with("[transcriber")
            || lower.starts_with("produced by")
            || lower.starts_with("e-text prepared by")
            || lower.starts_with("(this file was produced")
            || lower.starts_with("this file was produced");
        if note_start {
            dropped.notices += 1;
            // A transcriber's note near the end runs to the end of the text.
            if lower.contains("transcriber") && n * 5 > total * 4 {
                break;
            }
            in_note = lower.contains("transcriber");
            continue;
        }
        if in_note && (indented || lower.starts_with('[') || lower.starts_with('*')) {
            dropped.notices += 1;
            continue;
        }
        in_note = false;
        // Boxed or bracketed transcriber's notes inside the text.
        if lower.contains("transcriber")
            && (joined.chars().count() < 400 || lower.starts_with(['[', '|', '+', '(']))
        {
            dropped.notices += 1;
            continue;
        }
        if names_gutenberg(&joined) {
            dropped.notices += 1;
            continue;
        }
        let t = joined.trim();
        if t == "[Illustration]" || t.chars().all(|c| c == '*' || c.is_whitespace()) {
            continue;
        }
        let pre = is_preformatted(&lines);
        let text = if pre {
            lines
                .iter()
                .map(|l| l.trim_end())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            t.to_string()
        };
        let text = figure_caption(&text);
        out.push(Para {
            text: escape_markdown(&text),
            indented,
            pre,
        });
    }
    out
}

/// A table, a list, or verse: several lines, most of them short or set with spaces.
fn is_preformatted(lines: &[&str]) -> bool {
    if lines.len() < 2 {
        return false;
    }
    let spaced = lines
        .iter()
        .filter(|l| l.trim().contains("   ") || l.starts_with("  "))
        .count();
    let short = lines
        .iter()
        .filter(|l| l.trim().chars().count() < 40)
        .count();
    spaced * 2 >= lines.len() || (lines.len() >= 3 && short * 5 >= lines.len() * 4)
}

/// `[Illustration: FIG. 1.--Rope.]` becomes `Figure: FIG. 1.--Rope.`
fn figure_caption(text: &str) -> String {
    let t = text.trim();
    for open in ["[Illustration:", "[Illustration"] {
        if let Some(rest) = t.strip_prefix(open)
            && let Some(inner) = rest.strip_suffix(']')
        {
            let inner = inner.trim().trim_start_matches(':').trim();
            return if inner.is_empty() {
                String::new()
            } else {
                format!("Figure: {inner}")
            };
        }
    }
    text.to_string()
}

/// Keep book text from reading as a markdown heading, page marker, or picture.
fn escape_markdown(text: &str) -> String {
    if text.starts_with('#') || text.starts_with("<!--") || text.starts_with("![") {
        format!("\\{text}")
    } else {
        text.to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Section {
    /// `None` for the front matter before the first heading.
    heading: Option<String>,
    /// Subheadings inside the section, kept as `##` lines in the body.
    paras: Vec<String>,
}

/// What a heading paragraph is.
#[derive(Debug, Clone, PartialEq)]
enum Heading {
    /// `CHAPTER IV` (label) and the title after it on the same paragraph, if any.
    Chapter(String, Option<String>),
    /// A short capitalized line on its own.
    Caps(String),
}

fn heading_of(p: &Para) -> Option<Heading> {
    if p.indented || p.text.chars().count() > 90 {
        return None;
    }
    let t = p.text.trim().trim_end_matches('.').trim();
    let mut words = t.split_whitespace();
    let first = words.next()?;
    let second = words.next();
    let is_label_word = matches!(
        first.to_ascii_uppercase().as_str(),
        "CHAPTER" | "PART" | "LESSON" | "SECTION" | "BOOK"
    );
    if is_label_word
        && let Some(num) = second
        && is_number(num.trim_end_matches(['.', ':']))
    {
        let label = format!("{} {}", first, num.trim_end_matches(['.', ':']));
        let rest: String = t
            .split_whitespace()
            .skip(2)
            .collect::<Vec<_>>()
            .join(" ")
            .trim_start_matches(['.', ':', '-'])
            .trim()
            .to_string();
        return Some(Heading::Chapter(
            label.to_ascii_uppercase(),
            (!rest.is_empty()).then_some(rest),
        ));
    }
    if p.pre || p.text.contains('\n') {
        return None;
    }
    // A chapter number on its own: `XIII.`
    if t.chars().count() <= 8 && t.chars().any(|c| c.is_alphabetic()) && is_number(t) && t != "I" {
        return Some(Heading::Chapter(format!("CHAPTER {t}"), None));
    }
    let letters = t.chars().filter(|c| c.is_alphabetic()).count();
    if letters >= 3
        && t.chars().count() <= 80
        && t.chars()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_uppercase())
        && !t.starts_with("Figure:")
        && !t.starts_with('[')
    {
        return Some(Heading::Caps(t.to_string()));
    }
    None
}

/// The title after a bare `CHAPTER IV`: the next paragraph when it is a caps heading,
/// or a short capitalized paragraph (long titles are often wrapped over two lines).
fn chapter_title(next: Option<&Para>, head: Option<&Option<Heading>>) -> Option<String> {
    let t = match head {
        Some(Some(Heading::Caps(t))) => t.clone(),
        Some(None) => {
            let p = next?;
            let t = p.text.trim().to_string();
            let n = t.chars().count();
            let caps = t
                .chars()
                .filter(|c| c.is_alphabetic())
                .all(|c| c.is_uppercase());
            let starts_upper = t.chars().next().is_some_and(|c| c.is_uppercase());
            // A long title in capitals, or a short line such as "Classification of Soaps."
            let title = (caps && n <= 200) || (starts_upper && n <= 80);
            if p.pre || p.indented || !title || t.chars().filter(|c| c.is_alphabetic()).count() < 3
            {
                return None;
            }
            t
        }
        _ => return None,
    };
    (!is_index_heading(&t) && !is_skipped_heading(&t)).then_some(t)
}

fn is_number(s: &str) -> bool {
    !s.is_empty()
        && (s.chars().all(|c| c.is_ascii_digit())
            || s.to_ascii_uppercase()
                .chars()
                .all(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C')))
}

/// Headings that start a part of the book that is left out whole.
fn is_skipped_heading(h: &str) -> bool {
    let h = h.trim().trim_end_matches('.').to_ascii_uppercase();
    matches!(
        h.as_str(),
        "CONTENTS"
            | "TABLE OF CONTENTS"
            | "LIST OF ILLUSTRATIONS"
            | "ILLUSTRATIONS"
            | "LIST OF PLATES"
            | "PLATES"
            | "LIST OF FIGURES"
            | "FOOTNOTES"
    )
}

fn is_index_heading(h: &str) -> bool {
    let h = h.trim().trim_end_matches('.').to_ascii_uppercase();
    h == "INDEX" || h == "GENERAL INDEX" || h == "ALPHABETICAL INDEX"
}

/// A contents or index paragraph: most lines end in a page number.
fn is_contents_like(p: &Para) -> bool {
    let lines: Vec<&str> = p.text.lines().collect();
    if lines.len() < 3 {
        return false;
    }
    let numbered = lines
        .iter()
        .filter(|l| {
            l.trim_end()
                .rsplit(|c: char| c.is_whitespace() || c == '.' || c == ',')
                .next()
                .is_some_and(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()))
        })
        .count();
    numbered * 5 >= lines.len() * 3
}

/// Split at chapter headings when the book has at least three chapters, otherwise
/// at capitalized headings. A contents list that repeats the chapter labels before
/// the text is dropped, as are contents and illustration lists and the index.
fn split_sections(paras: Vec<Para>) -> Vec<Section> {
    let heads: Vec<Option<Heading>> = paras.iter().map(heading_of).collect();
    let chapters = heads
        .iter()
        .filter(|h| matches!(h, Some(Heading::Chapter(..))))
        .count();
    let by_chapter = chapters >= 3;

    // A contents list that names the chapters: from the first chapter label to the
    // place where that label comes again.
    let mut skip_until = 0;
    if by_chapter {
        let labels: Vec<(usize, &str)> = heads
            .iter()
            .enumerate()
            .filter_map(|(i, h)| match h {
                Some(Heading::Chapter(l, _)) => Some((i, l.as_str())),
                _ => None,
            })
            .collect();
        if let Some(&(first_i, first_l)) = labels.first()
            && let Some(&(again, _)) = labels.iter().skip(1).find(|(_, l)| *l == first_l)
        {
            // The list ends early at an introduction or preface: a caps heading
            // (not a chapter's own title) followed by a paragraph of text.
            let end = (first_i + 1..again)
                .find(|&j| {
                    matches!(&heads[j], Some(Heading::Caps(_)))
                        && !matches!(&heads[j - 1], Some(Heading::Chapter(_, None)))
                        && heads.get(j + 1).is_some_and(|h| h.is_none())
                        && paras
                            .get(j + 1)
                            .is_some_and(|p| p.text.chars().count() >= 300)
                })
                .unwrap_or(again);
            let chars = |ps: &[Para]| ps.iter().map(|p| p.text.chars().count()).sum::<usize>();
            // Only when the stretch is short next to the book (a contents list), not
            // when a book restarts its chapter numbers in a second part.
            if chars(&paras[first_i..end]) * 10 < chars(&paras) {
                skip_until = end;
            }
        }
    }

    let mut out: Vec<Section> = vec![Section {
        heading: None,
        paras: Vec::new(),
    }];
    let mut skipping = false;
    let mut i = 0;
    while i < paras.len() {
        let p = &paras[i];
        let in_list = by_chapter && skip_until > 0 && i < skip_until && {
            // Inside the contents stretch: from the first chapter label on.
            heads[..=i]
                .iter()
                .any(|h| matches!(h, Some(Heading::Chapter(..))))
        };
        if in_list {
            i += 1;
            continue;
        }
        // The text after a contents list (an introduction) is kept.
        if i == skip_until && skip_until > 0 {
            skipping = false;
        }
        let head = heads[i].clone();
        let text_of = |h: &Heading| match h {
            Heading::Chapter(l, t) => t.clone().unwrap_or_else(|| l.clone()),
            Heading::Caps(t) => t.clone(),
        };
        if let Some(h) = &head {
            let name = text_of(h);
            // The index, in the second half of the book (a contents list names it too).
            if is_index_heading(&name) && i * 2 > paras.len() {
                break;
            }
            if is_skipped_heading(&name) {
                skipping = true;
                i += 1;
                continue;
            }
        }
        let splits = match &head {
            Some(Heading::Chapter(..)) => true,
            Some(Heading::Caps(_)) => !by_chapter,
            None => false,
        };
        if splits {
            skipping = false;
            let mut title = text_of(head.as_ref().expect("a heading"));
            // `CHAPTER IV` on its own, then its title as the next caps paragraph.
            if let Some(Heading::Chapter(_, None)) = &head
                && let Some(t) = chapter_title(paras.get(i + 1), heads.get(i + 1))
            {
                title = t;
                i += 1;
            }
            out.push(Section {
                heading: Some(heading_case(&title)),
                paras: Vec::new(),
            });
            i += 1;
            continue;
        }
        if skipping || is_contents_like(p) {
            i += 1;
            continue;
        }
        let text = match &head {
            // A caps heading inside a chapter: a subheading.
            Some(Heading::Caps(t)) => format!("## {}", heading_case(t)),
            _ => p.text.clone(),
        };
        if !text.trim().is_empty() {
            out.last_mut().expect("never empty").paras.push(text);
        }
        i += 1;
    }
    out.retain(|s| !s.paras.is_empty());
    drop_contents_entries(out)
}

/// A short section whose heading comes again later is a contents entry (a contents
/// list with chapter summaries that the rules above did not catch): drop it.
fn drop_contents_entries(sections: Vec<Section>) -> Vec<Section> {
    let key = |s: &Section| s.heading.as_deref().map(|h| h.to_lowercase());
    let size = |s: &Section| s.paras.iter().map(|p| p.chars().count()).sum::<usize>();
    let n = sections.len();
    let keep: Vec<bool> = (0..n)
        .map(|i| {
            let Some(k) = key(&sections[i]) else {
                return true;
            };
            size(&sections[i]) >= 1_500
                || !sections[i + 1..]
                    .iter()
                    .any(|s| key(s).as_deref() == Some(k.as_str()))
        })
        .collect();
    sections
        .into_iter()
        .zip(keep)
        .filter_map(|(s, k)| k.then_some(s))
        .collect()
}

/// `SIMPLE KNOTS AND BENDS` becomes `Simple Knots and Bends`; mixed case is kept.
pub fn heading_case(s: &str) -> String {
    let s = s
        .trim()
        .trim_matches(['=', '_'])
        .trim()
        .trim_end_matches('.')
        .trim();
    if s.chars().any(|c| c.is_lowercase()) {
        return s.to_string();
    }
    const SMALL: &[&str] = &[
        "a", "an", "and", "as", "at", "by", "for", "from", "in", "into", "of", "on", "or", "the",
        "to", "with",
    ];
    s.split_whitespace()
        .enumerate()
        .map(|(i, w)| {
            let lower = w.to_lowercase();
            if i > 0 && SMALL.contains(&lower.as_str()) {
                return lower;
            }
            if is_number(w.trim_matches(|c: char| !c.is_alphanumeric())) && w.len() <= 6 {
                return w.to_string();
            }
            let mut out = String::new();
            let mut up = true;
            for c in lower.chars() {
                if up && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                    up = false;
                } else {
                    out.push(c);
                    if c == '-' || c == '(' || c == '"' {
                        up = true;
                    }
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lowercase words of `s` (letters and digits).
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The first [`SECTION_HAZARDS`] entry a heading matches.
pub fn section_hazard(heading: &str) -> Option<&'static str> {
    let ws = words(heading);
    SECTION_HAZARDS.iter().copied().find(|h| {
        let hw: Vec<&str> = h.split(' ').collect();
        ws.windows(hw.len()).any(|win| {
            win.iter().zip(&hw).all(|(w, e)| match e.strip_suffix('*') {
                Some(stem) => w.starts_with(stem),
                None => w == e,
            })
        })
    })
}

/// The first [`PARAGRAPH_HAZARDS`] phrase a paragraph holds.
pub fn paragraph_hazard(text: &str) -> Option<&'static str> {
    let ws = words(text);
    PARAGRAPH_HAZARDS.iter().copied().find(|h| {
        let hw: Vec<&str> = h.split(' ').collect();
        ws.windows(hw.len())
            .any(|win| win.iter().zip(&hw).all(|(a, b)| a == b))
    })
}

struct Group {
    title: String,
    body: String,
    /// Holds only front matter so far.
    untitled: bool,
}

/// Join short sections to the next and split long ones, so articles are
/// [`MIN_ARTICLE_CHARS`] to about [`MAX_ARTICLE_CHARS`].
fn group_sections(sections: Vec<Section>) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    let mut cur: Option<Group> = None;
    for s in sections {
        let title = s.heading.clone().unwrap_or_else(|| "Front Matter".into());
        let mut parts: Vec<String> = Vec::new();
        let mut buf = String::new();
        for p in &s.paras {
            if !buf.is_empty() && buf.chars().count() + p.chars().count() > MAX_ARTICLE_CHARS {
                parts.push(std::mem::take(&mut buf));
            }
            if !buf.is_empty() {
                buf.push_str("\n\n");
            }
            buf.push_str(p);
        }
        if !buf.is_empty() {
            parts.push(buf);
        }
        let n = parts.len();
        for (i, part) in parts.into_iter().enumerate() {
            let t = if n > 1 {
                format!("{title} (part {} of {n})", i + 1)
            } else {
                title.clone()
            };
            let block = if s.heading.is_some() {
                format!("## {t}\n\n{part}")
            } else {
                part
            };
            match &mut cur {
                Some(g) => {
                    // Front matter joined to a chapter takes the chapter's title.
                    if g.untitled && s.heading.is_some() {
                        g.title = t.clone();
                        g.untitled = false;
                    }
                    g.body.push_str("\n\n");
                    g.body.push_str(&block);
                }
                None => {
                    cur = Some(Group {
                        title: t.clone(),
                        body: block,
                        untitled: s.heading.is_none(),
                    })
                }
            }
            if cur
                .as_ref()
                .is_some_and(|g| g.body.chars().count() >= MIN_ARTICLE_CHARS)
            {
                out.push(cur.take().expect("just checked"));
            }
        }
    }
    if let Some(g) = cur {
        match out.last_mut() {
            // A short tail joins the article before it.
            Some(last) if g.body.chars().count() < MIN_ARTICLE_CHARS / 2 => {
                last.body.push_str("\n\n");
                last.body.push_str(&g.body);
            }
            _ => out.push(g),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Book {
        Book {
            gutenberg_id: 13510,
            title: "Knots, Splices and Rope Work".into(),
            short: None,
            author: "A. Hyatt Verrill".into(),
            year: 1917,
            topic: "Knots".into(),
            drop_sections: Vec::new(),
            sha256: None,
        }
    }

    /// A book with three chapters, each about 3,000 characters of plain text; the
    /// second chapter's subsections come from `subs` ((caps heading, text) pairs).
    fn chapters(second: &str, subs: &[(&str, &str)]) -> String {
        let mut s = String::from("*** START OF THE PROJECT GUTENBERG EBOOK HENS ***\n\n");
        let body = |s: &mut String| {
            for _ in 0..12 {
                s.push_str(LONG);
                s.push_str("\n\n");
            }
        };
        s.push_str("CHAPTER I\n\nHOUSING\n\n");
        body(&mut s);
        s.push_str(&format!("CHAPTER II\n\n{second}\n\n"));
        body(&mut s);
        for (h, t) in subs {
            s.push_str(&format!("{h}\n\n{t}\n\n{t}\n\n"));
        }
        s.push_str("CHAPTER III\n\nFEEDING\n\n");
        body(&mut s);
        s.push_str("*** END OF THE PROJECT GUTENBERG EBOOK HENS ***\n");
        s
    }

    const LONG: &str = "Before taking up the matter of knots and splices in detail it may be well to give attention to cordage in general. Cordage, in its broadest sense, includes all forms and kinds of rope, string, twine, cable, and so on, formed of braided or twisted strands.";

    fn sample() -> String {
        let mut s = String::from(
            "The Project Gutenberg eBook of Knots\n\nThis eBook is for the use of anyone anywhere.\n\nCredits: the Project Gutenberg Online Distributed Proofreading Team\n\n*** START OF THE PROJECT GUTENBERG EBOOK KNOTS ***\n\nNote: Project Gutenberg also has an HTML version of this file\n      which includes the original illustrations.\n\nTranscriber's notes:\n\n   Corrected spellings\n     'casualities' to 'casualties'\n\nKNOTS, SPLICES AND ROPE WORK\n\nby\n\nA. HYATT VERRILL\n\nCONTENTS\n\nCHAPTER I\n\nCORDAGE\n\nKinds of Rope. Strength of Ropes.\n\nCHAPTER II\n\nSIMPLE KNOTS\n\nCHAPTER III\n\nDISEASES OF ROPE MAKERS\n\nINDEX\n\nINTRODUCTION\n\n",
        );
        s.push_str(&"The history of ropes and knots is so dim and ancient that really little is known of it. ".repeat(4));
        s.push_str("\n\n");
        s.push_str("CHAPTER I\n\nCORDAGE\n\n");
        for _ in 0..12 {
            s.push_str(LONG);
            s.push_str("\n\n");
        }
        s.push_str("[Illustration: FIG. 1.--Construction of rope.]\n\n");
        s.push_str("Dust the hemp with Paris green to keep insects away.\n\n");
        s.push_str("CHAPTER II\n\nSIMPLE KNOTS\n\n");
        for _ in 0..12 {
            s.push_str("The square knot is made of two overhand knots tied in opposite directions, and it holds well when both ends are pulled.\n\n");
        }
        s.push_str("STRENGTH OF ROPES\n\n");
        s.push_str("A five-inch rope carries about five tons.\n\n");
        s.push_str("CHAPTER III\n\nDISEASES OF ROPE MAKERS\n\nBleed the patient freely.\n\n");
        s.push_str("INDEX\n\nBends, 12\nBowline, 14\nClove hitch, 20\n\n");
        s.push_str("*** END OF THE PROJECT GUTENBERG EBOOK KNOTS ***\n\nSTART: FULL LICENSE\n\nProject Gutenberg is a registered trademark.\n");
        s
    }

    #[test]
    fn the_shipped_list_is_valid() {
        let list = parse_list(BOOKS_JSON).unwrap();
        assert!(list.books.len() >= 40, "{}", list.books.len());
        assert!(list.books.iter().all(|b| b.year <= LAST_YEAR));
        for t in TOPICS {
            assert!(list.books.iter().any(|b| b.topic == *t), "no book on {t}");
        }
        for b in &list.books {
            assert!(!b.credit().contains('\u{2014}') && !b.credit().contains('\u{2013}'));
            assert!(
                b.source_url()
                    .starts_with("https://www.gutenberg.org/ebooks/")
            );
            assert!(b.text_url().starts_with(MIRROR));
            assert!(b.sha256.is_some(), "book {} has no sha256", b.gutenberg_id);
        }
    }

    #[test]
    fn refuses_late_or_unknown_books() {
        let late = r#"{"version":1,"books":[{"gutenberg_id":1,"title":"A","author":"B","year":1931,"topic":"Knots"}]}"#;
        assert!(parse_list(late).is_err());
        let topic = r#"{"version":1,"books":[{"gutenberg_id":1,"title":"A","author":"B","year":1900,"topic":"Medicine"}]}"#;
        assert!(parse_list(topic).is_err());
        let both = r#"{"version":1,"books":[{"gutenberg_id":1,"title":"A","author":"B","year":1900,"topic":"Knots"}],"left_out":[{"gutenberg_id":1,"title":"A","why":"x"}]}"#;
        assert!(parse_list(both).is_err());
    }

    #[test]
    fn strips_the_license_and_every_mention() {
        let mut d = Dropped::default();
        let arts = book_articles(&book(), &sample(), &mut d).unwrap();
        for a in &arts {
            assert!(!names_gutenberg(&a.body), "{}", a.body);
            assert!(!a.body.contains("registered trademark"));
            assert!(!a.body.contains("casualities"));
            assert_eq!(a.license, "public-domain");
            assert_eq!(a.category.as_deref(), Some("Knots"));
            assert!(a.credit.as_deref().unwrap().contains("1917"));
        }
        assert!(d.notices >= 3, "{}", d.notices);
        assert!(strip_license("no markers here").is_err());
    }

    #[test]
    fn splits_chapters_and_leaves_out_hazards() {
        let mut d = Dropped::default();
        let arts = book_articles(&book(), &sample(), &mut d).unwrap();
        let titles: Vec<&str> = arts.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Knots, Splices and Rope Work (1917): Cordage",
                "Knots, Splices and Rope Work (1917): Simple Knots",
            ],
            "{titles:?}"
        );
        // The contents list is not text.
        assert!(!arts[0].body.contains("Kinds of Rope. Strength"));
        assert!(arts[0].body.contains("Hyatt Verrill"));
        // The introduction after the contents list is kept; the list's INDEX entry
        // does not end the book.
        assert!(arts[0].body.contains("The history of ropes"));
        // Subheadings stay inside the chapter.
        assert!(arts[1].body.contains("## Strength of Ropes"));
        assert!(
            arts[0]
                .body
                .contains("Figure: FIG. 1.--Construction of rope.")
        );
        let all: String = arts.iter().map(|a| a.body.as_str()).collect();
        assert!(!all.contains("Paris green"));
        assert!(!all.contains("Bleed the patient"));
        assert!(!all.contains("Bowline, 14"));
        assert_eq!(d.sections.len(), 1);
        assert_eq!(d.sections[0].2, "disease*");
        assert_eq!(d.paragraphs.get("paris green"), Some(&1));
    }

    #[test]
    fn hazard_subheadings_inside_a_chapter_are_left_out() {
        let text = chapters(
            "CARE OF THE FLOCK",
            &[
                (
                    "DISEASES OF POULTRY",
                    "Give each sick hen a spoonful of the remedy mixture.",
                ),
                ("THE ROOST", "Set the roost poles two feet from the floor."),
            ],
        );
        let mut d = Dropped::default();
        let arts = book_articles(&book(), &text, &mut d).unwrap();
        let all: String = arts.iter().map(|a| a.body.as_str()).collect();
        assert!(!all.contains("remedy mixture"), "{all}");
        assert!(!all.contains("Diseases of Poultry"));
        // The next subsection is kept.
        assert!(all.contains("## The Roost"));
        assert!(all.contains("roost poles"));
        assert_eq!(d.sections.len(), 1);
        assert_eq!(d.sections[0].1, "Diseases of Poultry");
        assert_eq!(d.sections[0].2, "disease*");
    }

    #[test]
    fn cold_pack_canning_and_listed_sections_are_left_out() {
        let steps = "With vegetables add one level teaspoonful of salt to each quart and fill with boiling water.";
        // A chapter named for cold-pack canning.
        let text = chapters("HOME COLD-PACK CANNING", &[]);
        let mut d = Dropped::default();
        let arts = book_articles(&book(), &text, &mut d).unwrap();
        assert!(arts.iter().all(|a| !a.title.contains("Cold-Pack")));
        assert_eq!(d.sections[0].2, "cold pack");
        // A subsection the book's drop_sections names, and one with the hazard words.
        let text = chapters(
            "CANNING FRUIT",
            &[
                (
                    "CANNED FRUIT COOKED IN THE OVEN",
                    "Set the jars in a moderate oven.",
                ),
                ("THE COLD PACK", steps),
                (
                    "CANNED FRUIT COOKED IN A WATER BATH",
                    "Set the jars on a rack in the boiler.",
                ),
            ],
        );
        let mut b = book();
        b.drop_sections = vec!["Canned Fruit Cooked in the Oven".into()];
        let mut d = Dropped::default();
        let arts = book_articles(&b, &text, &mut d).unwrap();
        let all: String = arts.iter().map(|a| a.body.as_str()).collect();
        assert!(!all.contains("moderate oven"), "{all}");
        assert!(!all.contains("teaspoonful of salt"));
        assert!(all.contains("rack in the boiler"));
        let why: Vec<&str> = d.sections.iter().map(|s| s.2.as_str()).collect();
        assert_eq!(why, ["drop_sections", "cold pack"]);
    }

    #[test]
    fn hashes_are_checked_in_the_list() {
        let bad = r#"{"version":1,"books":[{"gutenberg_id":1,"title":"A","author":"B","year":1900,"topic":"Knots","sha256":"abc"}]}"#;
        assert!(parse_list(bad).is_err());
    }

    #[test]
    fn hazard_words_match_whole_words() {
        assert_eq!(section_hazard("Home Cold-Pack Canning"), Some("cold pack"));
        assert_eq!(section_hazard("A Cold Spring and a Pack Horse"), None);
        assert_eq!(section_hazard("Diseases of Poultry"), Some("disease*"));
        assert_eq!(section_hazard("Spraying the Orchard"), Some("spray*"));
        assert_eq!(section_hazard("Physical Properties of Soil"), None);
        assert_eq!(section_hazard("Accidents and Antidotes"), Some("antidote*"));
        assert_eq!(section_hazard("The Nursery Bed"), None);
        assert_eq!(section_hazard("Shacks Without Injury to the Trees"), None);
        assert_eq!(section_hazard("The Care of Infants"), Some("infant*"));
        assert_eq!(
            paragraph_hazard("Use a mercury thermometer."),
            Some("mercury")
        );
        assert_eq!(paragraph_hazard("The physical state of the soil."), None);
        assert_eq!(
            paragraph_hazard("Dust with Paris  green."),
            Some("paris green")
        );
        assert_eq!(
            paragraph_hazard("Paint it with white lead."),
            Some("white lead")
        );
        assert_eq!(paragraph_hazard("A lead pencil and white paper."), None);
    }

    #[test]
    fn headings_and_captions() {
        assert_eq!(
            heading_case("SIMPLE KNOTS AND BENDS"),
            "Simple Knots and Bends"
        );
        assert_eq!(
            heading_case("HOW TO MAKE A BEE-HIVE."),
            "How to Make a Bee-Hive"
        );
        assert_eq!(heading_case("Making the Hive"), "Making the Hive");
        assert_eq!(heading_case("PART II"), "Part II");
        assert_eq!(
            heading_case("=Diseases and Enemies.="),
            "Diseases and Enemies"
        );
        assert_eq!(heading_case("_Testing_"), "Testing");
        let p = |t: &str| Para {
            text: t.into(),
            indented: false,
            pre: false,
        };
        assert_eq!(
            chapter_title(
                Some(&p("THE HONEY BEE CAPABLE OF BEING TAMED OR DOMESTICATED TO A MOST SURPRISING DEGREE.")),
                Some(&None)
            )
            .as_deref(),
            Some("THE HONEY BEE CAPABLE OF BEING TAMED OR DOMESTICATED TO A MOST SURPRISING DEGREE.")
        );
        assert_eq!(
            chapter_title(Some(&p("Classification of Soaps.")), Some(&None)).as_deref(),
            Some("Classification of Soaps.")
        );
        assert_eq!(
            chapter_title(
                Some(&p(
                    &"House-building in its simple forms is good work. ".repeat(3)
                )),
                Some(&None)
            ),
            None
        );
        assert_eq!(
            heading_of(&p("XIII.")),
            Some(Heading::Chapter("CHAPTER XIII".into(), None))
        );
        assert_eq!(
            heading_of(&p("CHAPTER IV. TIES")),
            Some(Heading::Chapter("CHAPTER IV".into(), Some("TIES".into())))
        );
        assert_eq!(
            heading_of(&p("THE SHOP")),
            Some(Heading::Caps("THE SHOP".into()))
        );
        assert_eq!(heading_of(&p("The shop is warm.")), None);
        assert_eq!(
            figure_caption("[Illustration: FIG. 2.--Bolt-rope.]"),
            "Figure: FIG. 2.--Bolt-rope."
        );
        assert_eq!(figure_caption("[Illustration]"), "");
        assert_eq!(escape_markdown("# 4 wire"), "\\# 4 wire");
    }

    #[test]
    fn contents_entries_with_summaries_are_dropped() {
        let sec = |h: &str, text: &str| Section {
            heading: Some(h.into()),
            paras: vec![text.into()],
        };
        let long = "Text of the chapter. ".repeat(100);
        let out = drop_contents_entries(vec![
            sec("Clothing", "Summary--of the chapter--in a line"),
            sec("Food", &long),
            sec("Clothing", &long),
            sec("Food", &long),
        ]);
        let heads: Vec<_> = out.iter().map(|s| s.heading.clone().unwrap()).collect();
        assert_eq!(heads, ["Food", "Clothing", "Food"]);
    }

    #[test]
    fn long_sections_split_into_parts() {
        let para = "word ".repeat(2_000);
        let s = Section {
            heading: Some("Long".into()),
            paras: vec![para.clone(); 20],
        };
        let g = group_sections(vec![s]);
        assert!(g.len() >= 3, "{}", g.len());
        assert!(g[0].title.starts_with("Long (part 1 of "));
        assert!(
            g.iter()
                .all(|g| g.body.chars().count() <= MAX_ARTICLE_CHARS + 20)
        );
    }
}
