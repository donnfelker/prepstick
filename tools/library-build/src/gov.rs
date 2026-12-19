//! US government sources: military and FEMA manuals (PDF), the USDA canning guide
//! (PDF), Ready.gov and EPA pages (HTML), and CDC pages through the CDC content
//! syndication API (cdc.gov itself refuses scripted requests).

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::html::{self, ImageRef, Options};
use crate::http::Http;
use crate::pack::{NewArticle, PackWriter};
use crate::pdf;
use crate::scan;
use crate::sources::{self, Manual, Split};

pub const LICENSE: &str = "public-domain";
/// US government works hosted off .gov (archive.org, nchfp.uga.edu) still rank as
/// official sources.
const OFFICIAL: f64 = prepstick_library::schema::WEIGHT_OFFICIAL;

/// Fetch PDF manuals, one article per chapter (or one per file).
pub fn manuals(http: &mut Http, w: &mut PackWriter, list: &[Manual]) -> Result<()> {
    for m in list {
        let path = match http.get_file(m.url) {
            Ok(p) => p,
            Err(e) => {
                w.skipped.push((m.url.into(), format!("{e:#}")));
                continue;
            }
        };
        if let Some(want) = m.sha256 {
            use sha2::Digest;
            let got = hex::encode(sha2::Sha256::digest(std::fs::read(&path)?));
            if got != want {
                w.skipped.push((
                    m.url.into(),
                    format!("SHA-256 {got} is not the reviewed file's {want}; review the new file and update sources.rs"),
                ));
                continue;
            }
        }
        let sections = manual_sections(m, &path).with_context(|| m.url.to_string())?;
        let skipped = |s: &pdf::Section| m.skip_chapters.iter().any(|p| s.title.starts_with(p));
        // Pages of chapters left out: from a left-out chapter's first page to the page
        // before the next chapter starts. They are cut from the shipped PDF too.
        let mut cut: Vec<(u32, u32)> = Vec::new();
        let original = if m.ship_original {
            let total = pdf::page_count(&path)?;
            for (i, s) in sections.iter().enumerate() {
                if !skipped(s) {
                    continue;
                }
                let start = pdf::first_page(&s.body)
                    .with_context(|| format!("{}: {:?} has no page", m.slug, s.title))?;
                let end = sections
                    .get(i + 1)
                    .and_then(|n| pdf::first_page(&n.body))
                    .map_or(total, |n| n.saturating_sub(1));
                if end >= start {
                    cut.push((start, end));
                }
            }
            let bytes = if cut.is_empty() {
                std::fs::read(&path)?
            } else {
                pdf::cut_pages(&path, total, &cut)?
            };
            Some(w.save_original(m.slug, &bytes)?)
        } else {
            println!(
                "{}: text only, the PDF and its pictures are not shipped",
                m.slug
            );
            None
        };
        let renumber = |n: u32| n - pdf::pages_cut_before(&cut, n);
        for (i, s) in sections.into_iter().enumerate() {
            if skipped(&s) {
                println!(
                    "{}: left out {:?} (and its PDF pages {cut:?})",
                    m.slug, s.title
                );
                continue;
            }
            let mut body = pdf::renumber_pages(&s.body, renumber);
            if m.pesticide_rule {
                let (kept, dropped) = drop_pesticides(&body);
                for d in dropped {
                    println!("{}: {:?}: left out {d}", m.slug, s.title);
                }
                body = kept;
            }
            let title = if s.title.is_empty() {
                m.title.to_string()
            } else {
                format!("{}, {}", m.title, s.title)
            };
            let slug = if s.title.is_empty() {
                m.slug.to_string()
            } else {
                format!("{}-{:02}-{}", m.slug, i, s.title)
            };
            w.write(NewArticle {
                slug,
                title,
                source_url: m.url.into(),
                license: LICENSE.into(),
                credit: Some(m.credit.into()),
                category: Some(m.category.into()),
                weight: Some(OFFICIAL),
                original: original.clone(),
                body,
            })?;
        }
    }
    Ok(())
}

/// A manual's text as sections, after its line drops and OCR repairs.
fn manual_sections(m: &Manual, path: &std::path::Path) -> Result<Vec<pdf::Section>> {
    // pdftotext prints U+FFFD for glyphs it cannot map (see `pdf::pdf_to_markdown`).
    let mut raw = pdf::pdftotext(path)?.replace('\u{FFFD}', " ");
    if !m.skip_pages.is_empty() {
        // Blank the pages, keeping the page count so page numbers stay right.
        raw = raw
            .split('\x0c')
            .enumerate()
            .map(|(i, p)| {
                if m.skip_pages.contains(&(i + 1)) {
                    ""
                } else {
                    p
                }
            })
            .collect::<Vec<_>>()
            .join("\x0c");
    }
    if !m.drop_lines.is_empty() {
        raw = drop_lines(&raw, m.drop_lines);
    }
    if let Some(ocr) = m.ocr {
        raw = scan::repair(&raw, ocr)?;
    }
    let opts = pdf::MdOptions {
        mixed_case_headings: m.mixed_case_headings,
    };
    Ok(match m.split {
        Split::Whole => vec![pdf::Section {
            title: String::new(),
            body: pdf::raw_to_markdown(&raw, &opts),
        }],
        Split::Chapters => pdf::split_chapters(&pdf::raw_to_markdown(&raw, &opts)),
        Split::Bylines => scan::byline_sections(&raw, &opts)?,
    })
}

/// Raw text without the lines that start with one of `prefixes`.
pub fn drop_lines(raw: &str, prefixes: &[&str]) -> String {
    raw.split('\x0c')
        .map(|page| {
            page.lines()
                .filter(|l| !prefixes.iter().any(|p| l.trim_start().starts_with(p)))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect::<Vec<_>>()
        .join("\x0c")
}

/// A `###` section whose heading holds one of these words is left out, up to the
/// next heading (whole words, lowercase; `*` matches any ending). The pesticide part
/// of the self-reliance pack's `gutenberg::SECTION_HAZARDS`
/// (`docs/decisions/2026-12-19-growing-food-pesticide-rule.md`).
pub const PESTICIDE_SECTIONS: &[&str] = &[
    "spray*",
    "dusting",
    "insecticide*",
    "fungicide*",
    "pesticide*",
    "herbicide*",
];

/// Pesticide classes. A sentence that names one is left out unless it warns
/// ([`WARNING_WORDS`]): "Forages sprayed or recently in contact with insecticides"
/// is in a list of what not to feed rabbits and stays.
pub const PESTICIDE_CLASSES: &[&str] = &[
    "insecticide*",
    "fungicide*",
    "pesticide*",
    "herbicide*",
    "miticide*",
    "nematicide*",
    "acaricide*",
];

/// Words that make a sentence naming a pesticide class a warning, which stays.
pub const WARNING_WORDS: &[&str] = &[
    "not",
    "don",
    "never",
    "avoid*",
    "harmful",
    "toxic",
    "residue*",
    "contact",
    "contaminat*",
    "danger*",
];

/// Pesticide products and active ingredients of the 1970s to 2010s. A sentence that
/// names one is always left out: products and rates from these years may no longer
/// be registered, and the label is the law.
pub const PESTICIDE_WORDS: &[&str] = &[
    "captan",
    "carbaryl",
    "sevin",
    "malathion",
    "diazinon",
    "rotenone",
    "pyrethrum",
    "pyrethrin*",
    "methoxychlor",
    "ddt",
    "lindane",
    "chlordane",
    "dieldrin",
    "aldrin",
    "heptachlor",
    "toxaphene",
    "parathion",
    "benomyl",
    "maneb",
    "zineb",
    "ferbam",
    "thiram",
    "metaldehyde",
    "bordeaux",
    "dicofol",
    "kelthane",
    "dacthal",
];

fn lower_words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn first_match(text: &str, list: &[&'static str]) -> Option<&'static str> {
    let ws = lower_words(text);
    list.iter().copied().find(|e| {
        ws.iter().any(|w| match e.strip_suffix('*') {
            Some(stem) => w.starts_with(stem),
            None => w == e,
        })
    })
}

/// Why a sentence is left out, or `None` to keep it.
pub fn pesticide_sentence(sentence: &str) -> Option<&'static str> {
    first_match(sentence, PESTICIDE_WORDS).or_else(|| {
        first_match(sentence, PESTICIDE_CLASSES)
            .filter(|_| first_match(sentence, WARNING_WORDS).is_none())
    })
}

/// Split a paragraph into sentences: after `.`, `?` or `!` and a space, when the
/// next word starts with a capital letter or a digit. Abbreviations ("U.S. Department")
/// can split a sentence in two; each part is then judged on its own.
pub fn sentences(p: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let b = p.as_bytes();
    for i in 0..b.len() {
        if matches!(b[i], b'.' | b'?' | b'!')
            && b.get(i + 1) == Some(&b' ')
            && b.get(i + 2)
                .is_some_and(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            out.push(&p[start..=i]);
            start = i + 2;
        }
    }
    if start < p.len() {
        out.push(&p[start..]);
    }
    out
}

/// Leave out pesticide sections and sentences from a manual's markdown
/// (`docs/decisions/2026-12-19-growing-food-pesticide-rule.md`). A `###` section
/// whose heading matches [`PESTICIDE_SECTIONS`] goes up to the next heading; in other
/// text, each sentence that names a product ([`PESTICIDE_WORDS`]) or a class
/// ([`PESTICIDE_CLASSES`], unless it warns) goes, and a paragraph left with no
/// sentence goes. Headings, page markers, and the rest stay. Returns the kept
/// markdown and one line per left-out section, section paragraph, or sentence.
pub fn drop_pesticides(md: &str) -> (String, Vec<String>) {
    let mut kept: Vec<String> = Vec::new();
    let mut dropped = Vec::new();
    let mut in_section: Option<&'static str> = None;
    let short = |b: &str| b.chars().take(90).collect::<String>();
    for block in md.split("\n\n") {
        let t = block.trim();
        if prepstick_library::chunk::page_marker(t).is_some() || t.is_empty() {
            kept.push(block.to_string());
            continue;
        }
        if t.starts_with('#') {
            let heading = t.trim_start_matches('#').trim();
            // A chapter or article title ends a left-out section but is never one.
            in_section = if t.starts_with("### ") {
                first_match(heading, PESTICIDE_SECTIONS)
            } else {
                None
            };
            if let Some(w) = in_section {
                dropped.push(format!("section ({w}): {}", short(t)));
                continue;
            }
            kept.push(block.to_string());
            continue;
        }
        if let Some(w) = in_section {
            dropped.push(format!("  in section ({w}): {}", short(t)));
            continue;
        }
        let parts = sentences(t);
        let mut left: Vec<&str> = Vec::new();
        for s in parts {
            match pesticide_sentence(s) {
                Some(w) => dropped.push(format!("sentence ({w}): {s}")),
                None => left.push(s),
            }
        }
        // A list item keeps its marker only when its first sentence stays.
        let joined = left.join(" ");
        if joined.trim().is_empty() || joined.trim() == "-" {
            continue;
        }
        kept.push(if t.starts_with("- ") && !joined.starts_with("- ") {
            format!("- {joined}")
        } else {
            joined
        });
    }
    (kept.join("\n\n"), dropped)
}

pub fn usda(http: &mut Http, w: &mut PackWriter) -> Result<()> {
    for (slug, title, url) in sources::USDA {
        let path = match http.get_file(url) {
            Ok(p) => p,
            Err(e) => {
                w.skipped.push(((*url).into(), format!("{e:#}")));
                continue;
            }
        };
        let body = pdf::pdf_to_markdown(&path)?;
        let original = w.save_original(slug, &std::fs::read(&path)?)?;
        w.write(NewArticle {
            slug: (*slug).into(),
            title: format!("USDA Complete Guide to Home Canning, {title}"),
            source_url: (*url).into(),
            license: LICENSE.into(),
            credit: Some(sources::USDA_CREDIT.into()),
            category: Some(sources::USDA_CATEGORY.into()),
            weight: Some(OFFICIAL),
            original: Some(original),
            body,
        })?;
    }
    Ok(())
}

/// Page title from `<h1>`, else `<title>` without the site suffix.
fn page_title(page: &str) -> Option<String> {
    html::select_text(page, "main h1, article h1, h1").or_else(|| {
        html::select_text(page, "title")
            .map(|t| t.split(['|', '–']).next().unwrap_or(&t).trim().to_string())
    })
}

/// Convert one government HTML page. Returns (title, markdown, pictures); with
/// `images` false the picture list is empty and the markdown has no placeholders.
pub fn convert_page(
    page: &str,
    roots: &[&str],
    images: bool,
) -> Option<(String, String, Vec<ImageRef>)> {
    let title = page_title(page)?;
    let (body, pictures) = html::to_markdown_with_images(
        page,
        &Options {
            roots,
            images,
            drop: &[
                // The CDC page header photo: decorative, and often licensed stock.
                "#page-summary-image",
                ".usa-breadcrumb",
                ".breadcrumb",
                ".usa-sidenav",
                ".sidenav",
                ".field--name-field-related-content",
                ".social-share",
                ".share-links",
                ".page-last-reviewed",
                ".last-reviewed",
                ".visually-hidden",
                ".sr-only",
                ".usa-sr-only",
                ".element-invisible",
                ".dfe-section__nav",
                ".onThisPageAnchor",
                "#related-content",
                ".related-content",
                ".usa-banner",
                ".l-sidebar",
                ".disclaimer",
                ".view-translations-available",
                ".translations-available",
                "ul.list--pipeline",
                "a.fema-link[href^=\"#\"]",
            ],
            stop_headings: &[
                "Related Content",
                "Related Resources",
                "Related Links",
                "Related Pages",
                "Resources",
                "Additional Resources",
                "Sources",
                "References",
            ],
        },
    );
    if body.trim().len() < 200 {
        return None;
    }
    // Start with the title as a heading if the body does not already.
    let body = if body.starts_with("# ") {
        body
    } else {
        format!("# {title}\n\n{body}")
    };
    Some((title, body, pictures))
}

/// Largest and smallest picture kept (smaller ones are icons and spacers).
const MAX_IMAGE_BYTES: usize = 3_000_000;
const MIN_IMAGE_BYTES: usize = 2_000;
/// Path parts of site chrome (themes, icons, logos), not page content.
const CHROME_PATHS: &[&str] = &[
    "/themes/",
    "/profiles/",
    "/modules/",
    "/core/",
    "icon",
    "logo",
    "sprite",
    "spacer",
    "pixel",
    "badge",
    "button",
    "banner",
];
/// File name marks of stock photo agencies, whose pictures are licensed, not public domain.
const STOCK_MARKS: &[&str] = &[
    "getty",
    "istock",
    "shutterstock",
    "adobestock",
    "adobe-stock",
    "adobe_stock",
    "dreamstime",
    "alamy",
    "123rf",
    "depositphotos",
    "stocksy",
];

fn scheme_host(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    Some((scheme, host))
}

/// Absolute URL of `src` on the page at `base`.
pub fn resolve_url(base: &str, src: &str) -> Option<String> {
    let src = src.trim();
    if src.starts_with("http://") || src.starts_with("https://") {
        return Some(src.to_string());
    }
    let (scheme, host) = scheme_host(base)?;
    if let Some(rest) = src.strip_prefix("//") {
        return Some(format!("{scheme}://{rest}"));
    }
    if src.starts_with('/') {
        return Some(format!("{scheme}://{host}{src}"));
    }
    let path = base.split(['?', '#']).next()?;
    let dir = &path[..path.rfind('/')? + 1];
    Some(format!("{dir}{src}"))
}

/// Why a picture URL is not kept, or `None` to keep it. `host` is the page's own host.
pub fn picture_refused(url: &str, host: &str) -> Option<&'static str> {
    let Some((_, h)) = scheme_host(url) else {
        return Some("not a web address");
    };
    if !h.eq_ignore_ascii_case(host) {
        return Some("on another host");
    }
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    let file = path.rsplit('/').next().unwrap_or("");
    let ext = file.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    if !prepstick_library::build::IMAGE_EXTENSIONS.contains(&ext) {
        return Some("not a PNG, JPEG, GIF, or WebP file");
    }
    if CHROME_PATHS.iter().any(|c| path.contains(c)) {
        return Some("site chrome");
    }
    if STOCK_MARKS.iter().any(|m| path.contains(m)) {
        return Some("a stock photo");
    }
    None
}

/// File extension from the picture's first bytes, or `None` if it is not a raster
/// image this app serves.
pub fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Replace each picture placeholder in `body` with a saved picture, or remove it.
/// `base` is the URL the page was fetched from (for relative links) and `host` the
/// page's own host. A picture used twice in one article is kept once.
fn keep_pictures(
    http: &mut Http,
    w: &mut PackWriter,
    base: &str,
    host: &str,
    body: &str,
    pictures: &[ImageRef],
) -> String {
    let mut done: Vec<Option<String>> = Vec::with_capacity(pictures.len());
    let mut seen = std::collections::HashSet::new();
    for pic in pictures {
        let block = (|| {
            if !w.keep_images {
                return None;
            }
            let url = resolve_url(base, &pic.src)?;
            if let Some(why) = picture_refused(&url, host) {
                w.pictures_refused.push((url, why.to_string()));
                return None;
            }
            if !seen.insert(url.clone()) {
                return None;
            }
            let bytes = match http.get_bytes(&url) {
                Ok(b) => b,
                Err(e) => {
                    w.pictures_refused.push((url, format!("{e:#}")));
                    return None;
                }
            };
            let Some(kind) = image_kind(&bytes) else {
                w.pictures_refused.push((url, "not an image".into()));
                return None;
            };
            if !(MIN_IMAGE_BYTES..=MAX_IMAGE_BYTES).contains(&bytes.len()) {
                w.pictures_refused
                    .push((url, format!("{} bytes", bytes.len())));
                return None;
            }
            let rel = w.save_image(&bytes, kind).ok()?;
            Some(format!(
                "![{}]({rel} \"{}\")",
                pic.alt,
                url.replace('"', "%22")
            ))
        })();
        done.push(block);
    }
    let blocks: Vec<String> = body
        .split("\n\n")
        .filter_map(|b| {
            let t = b.trim();
            match (0..pictures.len()).find(|n| t == ImageRef::placeholder(*n)) {
                Some(n) => done[n].clone(),
                None => Some(b.to_string()),
            }
        })
        .collect();
    blocks.join("\n\n")
}

fn html_pages(
    http: &mut Http,
    w: &mut PackWriter,
    pages: &[(String, &str)],
    roots: &[&str],
    credit: Option<&str>,
) -> Result<()> {
    for (url, category) in pages {
        let page = match http.get_text(url) {
            Ok(p) => p,
            Err(e) => {
                w.skipped.push((url.clone(), format!("{e:#}")));
                continue;
            }
        };
        let Some((title, body, pictures)) = convert_page(&page, roots, w.keep_images) else {
            w.skipped
                .push((url.clone(), "no main content found".into()));
            continue;
        };
        let host = scheme_host(url)
            .map(|(_, h)| h.to_string())
            .unwrap_or_default();
        let body = keep_pictures(http, w, url, &host, &body, &pictures);
        let slug = url
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("page")
            .to_string();
        w.write(NewArticle {
            slug,
            title,
            source_url: url.clone(),
            license: LICENSE.into(),
            credit: credit.map(Into::into),
            category: Some((*category).into()),
            weight: None,
            original: None,
            body,
        })?;
    }
    Ok(())
}

pub fn ready_gov(http: &mut Http, w: &mut PackWriter) -> Result<()> {
    let pages: Vec<(String, &str)> = sources::READY_GOV
        .iter()
        .map(|(p, c)| (format!("https://www.ready.gov{p}"), *c))
        .collect();
    html_pages(
        http,
        w,
        &pages,
        &["main .region-content", "main", "article"],
        Some("Ready.gov, Federal Emergency Management Agency"),
    )
}

pub fn epa(http: &mut Http, w: &mut PackWriter) -> Result<()> {
    let pages: Vec<(String, &str)> = sources::EPA
        .iter()
        .map(|(u, c)| ((*u).to_string(), *c))
        .collect();
    html_pages(
        http,
        w,
        &pages,
        &["main article", "main", "#main-content"],
        Some("U.S. Environmental Protection Agency"),
    )
}

/// Single pages from `sources::FIRST_AID`, each with its own credit line.
pub fn first_aid(http: &mut Http, w: &mut PackWriter) -> Result<()> {
    for p in sources::FIRST_AID {
        let page = match http.get_text(p.fetch_url) {
            Ok(t) => t,
            Err(e) => {
                w.skipped.push((p.source_url.into(), format!("{e:#}")));
                continue;
            }
        };
        let Some((title, body, pictures)) = convert_page(&page, p.roots, w.keep_images) else {
            w.skipped
                .push((p.source_url.into(), "no main content found".into()));
            continue;
        };
        let host = scheme_host(p.source_url)
            .map(|(_, h)| h.to_string())
            .unwrap_or_default();
        let body = keep_pictures(http, w, p.fetch_url, &host, &body, &pictures);
        w.write(NewArticle {
            slug: p.slug.into(),
            title,
            source_url: p.source_url.into(),
            license: LICENSE.into(),
            credit: Some(p.credit.into()),
            category: Some(p.category.into()),
            // Federal health agencies; the archived CDC page is not on .gov.
            weight: Some(OFFICIAL),
            original: None,
            body,
        })?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct CdcList {
    results: Vec<CdcItem>,
    meta: CdcMeta,
}
#[derive(Deserialize)]
struct CdcMeta {
    pagination: CdcPagination,
}
#[derive(Deserialize)]
struct CdcPagination {
    #[serde(rename = "totalPages")]
    total_pages: u32,
}
#[derive(Deserialize, Clone)]
pub struct CdcItem {
    pub id: u64,
    pub name: String,
    #[serde(rename = "sourceUrl")]
    pub source_url: String,
}
#[derive(Deserialize)]
struct CdcSyndicate {
    results: CdcContent,
}
#[derive(Deserialize)]
struct CdcContent {
    content: String,
}

const CDC_API: &str = "https://tools.cdc.gov/api/v2/resources/media";

/// Category for a CDC catalog item, or `None` to skip it. Pages for public health
/// programs (`/php/`), data dashboards, and MMWR reports are skipped.
pub fn cdc_category(item: &CdcItem) -> Option<&'static str> {
    let url = item.source_url.to_ascii_lowercase();
    let rest = url.strip_prefix("https://www.cdc.gov/")?;
    if rest.contains("/php/") || rest.contains("/data-research/") || rest.contains("dashboard") {
        return None;
    }
    let lname = item.name.to_ascii_lowercase();
    if lname.contains("dashboard")
        || lname.contains("surveillance")
        || lname.contains("data and statistics")
    {
        return None;
    }
    let folder = rest.split('/').next()?;
    sources::CDC_FOLDERS
        .iter()
        .find(|(f, _)| *f == folder)
        .map(|(_, c)| *c)
}

pub fn cdc(http: &mut Http, w: &mut PackWriter) -> Result<()> {
    let mut items = Vec::new();
    // `pagenum` is 1-based; page 0 returns an empty list.
    let mut page = 1;
    loop {
        let url = format!("{CDC_API}?mediatype=html&language=english&max=100&pagenum={page}");
        let list: CdcList = serde_json::from_str(&http.get_text(&url)?)
            .with_context(|| format!("parsing {url}"))?;
        let done = list.results.is_empty() || page >= list.meta.pagination.total_pages;
        items.extend(list.results);
        if done {
            break;
        }
        page += 1;
    }
    println!("cdc: {} items in the syndication catalog", items.len());
    let mut seen = std::collections::HashSet::new();
    for item in items {
        let Some(category) = cdc_category(&item) else {
            continue;
        };
        if !seen.insert(item.source_url.clone()) {
            continue;
        }
        let url = format!("{CDC_API}/{}/syndicate", item.id);
        let content = match http
            .get_text(&url)
            .and_then(|t| Ok(serde_json::from_str::<CdcSyndicate>(&t)?))
        {
            Ok(s) => s.results.content,
            Err(e) => {
                w.skipped.push((item.source_url.clone(), format!("{e:#}")));
                continue;
            }
        };
        let page = format!("<html><body><main>{content}</main></body></html>");
        let Some((title, body, pictures)) = convert_page(&page, &["main"], w.keep_images) else {
            w.skipped
                .push((item.source_url.clone(), "no content".into()));
            continue;
        };
        let host = scheme_host(&item.source_url)
            .map(|(_, h)| h.to_string())
            .unwrap_or_default();
        let body = keep_pictures(http, w, &item.source_url, &host, &body, &pictures);
        let slug = item
            .source_url
            .trim_start_matches("https://www.cdc.gov/")
            .trim_end_matches("index.html")
            .trim_end_matches(".html")
            .to_string();
        w.write(NewArticle {
            slug,
            title: if title.is_empty() {
                item.name.clone()
            } else {
                title
            },
            source_url: item.source_url.clone(),
            license: LICENSE.into(),
            credit: Some("Centers for Disease Control and Prevention".into()),
            category: Some(category.into()),
            weight: None,
            original: None,
            body,
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pesticide_rule() {
        let md = "# Chapter 8\n\n<!-- page 3 -->\n\nCompost the weeds. Control aphids with malathion at 2 teaspoons per gallon. Hand pick the beetles.\n\n### Sprayers\n\nSprayers come in many sizes.\n\n<!-- page 4 -->\n\nClean them after use.\n\n### Crop Rotation\n\nRotate crops every year. Use an approved insecticide if needed.\n\n- Forages sprayed or recently in contact with insecticides\n\n- Use a fungicide on the seed.\n\nSoil mixes must be free of herbicide residue.";
        let (kept, dropped) = drop_pesticides(md);
        assert_eq!(
            kept,
            "# Chapter 8\n\n<!-- page 3 -->\n\nCompost the weeds. Hand pick the beetles.\n\n<!-- page 4 -->\n\n### Crop Rotation\n\nRotate crops every year.\n\n- Forages sprayed or recently in contact with insecticides\n\nSoil mixes must be free of herbicide residue."
        );
        assert_eq!(dropped.len(), 6, "{dropped:#?}");
        assert!(
            dropped[0].starts_with("sentence (malathion)"),
            "{dropped:#?}"
        );
        // Poisonings of animals by plants are not pesticide text.
        let (kept, dropped) =
            drop_pesticides("### Milkweed poisoning\n\nRabbits that eat milkweed die.");
        assert!(
            dropped.is_empty() && kept.contains("milkweed die"),
            "{kept}"
        );
    }

    #[test]
    fn sentence_split() {
        assert_eq!(
            sentences("One. Two? 3 more! the end. And U.S. Department"),
            ["One.", "Two?", "3 more! the end.", "And U.S.", "Department"]
        );
    }

    fn sample(name: &str) -> String {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/library/samples")
            .join(name);
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn converts_a_ready_gov_page() {
        let (title, body, _) = convert_page(
            &sample("ready-gov-water.html"),
            &["main .region-content", "main"],
            false,
        )
        .unwrap();
        assert_eq!(title, "Water");
        assert!(body.starts_with("# Water"), "{body}");
        assert!(body.contains("one gallon of water per person"), "{body}");
        assert!(!body.contains("Skip to main content"), "{body}");
    }

    #[test]
    fn converts_a_cdc_syndicated_page() {
        let content: CdcSyndicate = serde_json::from_str(&sample("cdc-syndicate.json")).unwrap();
        let page = format!(
            "<html><body><main>{}</main></body></html>",
            content.results.content
        );
        let (title, body, _) = convert_page(&page, &["main"], false).unwrap();
        assert!(!title.is_empty());
        assert!(body.starts_with("# "), "{body}");
        assert!(body.to_lowercase().contains("botulism"), "{body}");
    }

    #[test]
    fn only_current_manuals_and_federal_pages() {
        let slugs: Vec<_> = sources::MILITARY.iter().map(|m| m.slug).collect();
        assert_eq!(slugs, ["atp-3-50-21", "atp-4-02-11"]);
        for p in sources::FIRST_AID {
            let host = p.source_url.split('/').nth(2).unwrap();
            let federal = host.ends_with(".gov") || p.fetch_url.contains("/https://blogs.cdc.gov/");
            assert!(federal, "{}", p.source_url);
        }
    }

    #[test]
    fn ready_gov_pictures_are_found() {
        let (_, body, pics) = convert_page(
            &sample("ready-gov-water.html"),
            &["main .region-content", "main"],
            true,
        )
        .unwrap();
        assert!(!pics.is_empty());
        for (n, _) in pics.iter().enumerate() {
            assert!(body.contains(&ImageRef::placeholder(n)), "{body}");
        }
    }

    #[test]
    fn picture_rules() {
        let page = "https://www.ready.gov/water";
        assert_eq!(
            resolve_url(page, "/sites/default/files/a.png").as_deref(),
            Some("https://www.ready.gov/sites/default/files/a.png")
        );
        assert_eq!(
            resolve_url("https://www.epa.gov/a/b.html", "c.jpg").as_deref(),
            Some("https://www.epa.gov/a/c.jpg")
        );
        assert_eq!(
            resolve_url(page, "//www.ready.gov/x.png").as_deref(),
            Some("https://www.ready.gov/x.png")
        );
        let host = "www.cdc.gov";
        assert_eq!(
            picture_refused("https://www.cdc.gov/lyme/media/images/EM-rashes.jpg", host),
            None
        );
        assert!(
            picture_refused("https://www.cdc.gov/flu/media/GettyImages-123.jpg", host).is_some()
        );
        assert!(picture_refused("https://www2a.cdc.gov/x.jpg", host).is_some());
        assert!(picture_refused("https://www.cdc.gov/x.svg", host).is_some());
        assert!(
            picture_refused(
                "https://www.cdc.gov/profiles/readyd8_gov/themes/img/arrow.png",
                host
            )
            .is_some()
        );
        assert_eq!(image_kind(b"\x89PNG\r\n\x1a\nxxxx"), Some("png"));
        assert_eq!(image_kind(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(image_kind(b"<svg"), None);
    }

    #[test]
    fn cdc_categories() {
        let item = |u: &str, n: &str| CdcItem {
            id: 1,
            name: n.into(),
            source_url: u.into(),
        };
        assert_eq!(
            cdc_category(&item(
                "https://www.cdc.gov/botulism/about/index.html",
                "About Botulism"
            )),
            Some("Food and water illness")
        );
        assert_eq!(
            cdc_category(&item(
                "https://www.cdc.gov/botulism/php/surveillance/index.html",
                "x"
            )),
            None
        );
        assert_eq!(
            cdc_category(&item("https://www.cdc.gov/mmwr/volumes/1.htm", "x")),
            None
        );
        assert_eq!(
            cdc_category(&item("https://www.atsdr.cdc.gov/x.html", "x")),
            None
        );
    }
}
