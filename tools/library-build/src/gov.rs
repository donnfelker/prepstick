//! US government sources: military and FEMA manuals (PDF), the USDA canning guide
//! (PDF), Ready.gov and EPA pages (HTML), and CDC pages through the CDC content
//! syndication API (cdc.gov itself refuses scripted requests).

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::html::{self, Options};
use crate::http::Http;
use crate::pack::{NewArticle, PackWriter};
use crate::pdf;
use crate::sources::{self, Manual};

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
        let md = pdf::pdf_to_markdown(&path).with_context(|| m.url.to_string())?;
        let sections = if m.split_chapters {
            pdf::split_chapters(&md)
        } else {
            vec![pdf::Section {
                title: String::new(),
                body: md,
            }]
        };
        for (i, s) in sections.into_iter().enumerate() {
            if m.skip_chapters.iter().any(|p| s.title.starts_with(p)) {
                println!("{}: left out {:?}", m.slug, s.title);
                continue;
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
                body: s.body,
            })?;
        }
    }
    Ok(())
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
        w.write(NewArticle {
            slug: (*slug).into(),
            title: format!("USDA Complete Guide to Home Canning, {title}"),
            source_url: (*url).into(),
            license: LICENSE.into(),
            credit: Some(sources::USDA_CREDIT.into()),
            category: Some(sources::USDA_CATEGORY.into()),
            weight: Some(OFFICIAL),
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

/// Convert one government HTML page. Returns (title, markdown).
pub fn convert_page(page: &str, roots: &[&str]) -> Option<(String, String)> {
    let title = page_title(page)?;
    let body = html::to_markdown(
        page,
        &Options {
            roots,
            drop: &[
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
    Some((title, body))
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
        let Some((title, body)) = convert_page(&page, roots) else {
            w.skipped
                .push((url.clone(), "no main content found".into()));
            continue;
        };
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
        let Some((title, body)) = convert_page(&page, p.roots) else {
            w.skipped
                .push((p.source_url.into(), "no main content found".into()));
            continue;
        };
        w.write(NewArticle {
            slug: p.slug.into(),
            title,
            source_url: p.source_url.into(),
            license: LICENSE.into(),
            credit: Some(p.credit.into()),
            category: Some(p.category.into()),
            // Federal health agencies; the archived CDC page is not on .gov.
            weight: Some(OFFICIAL),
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
        let Some((title, body)) = convert_page(&page, &["main"]) else {
            w.skipped
                .push((item.source_url.clone(), "no content".into()));
            continue;
        };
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
            body,
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> String {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/library/samples")
            .join(name);
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn converts_a_ready_gov_page() {
        let (title, body) = convert_page(
            &sample("ready-gov-water.html"),
            &["main .region-content", "main"],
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
        let (title, body) = convert_page(&page, &["main"]).unwrap();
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
