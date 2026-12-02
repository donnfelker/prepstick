//! MedlinePlus: health topic summaries from the official bulk XML
//! (<https://medlineplus.gov/xml.html>) and the medical test pages under
//! `/lab-tests/`. Both are written by the National Library of Medicine and carry the
//! MedlinePlus credit line. The A.D.A.M. encyclopedia (`/ency/`) and the ASHP drug
//! monographs (`/druginfo/meds/`) are never fetched; the build refuses them anyway.

use anyhow::{Context, Result, bail};

use crate::html::{self, Options};
use crate::http::Http;
use crate::pack::{NewArticle, PackWriter};

pub const CREDIT: &str = "Courtesy of MedlinePlus from the National Library of Medicine";
const XML_INDEX: &str = "https://medlineplus.gov/xml.html";
const LAB_INDEX: &str = "https://medlineplus.gov/lab-tests/";

/// One health topic from the XML.
#[derive(Debug, Clone, PartialEq)]
pub struct Topic {
    pub title: String,
    pub url: String,
    pub also_called: Vec<String>,
    pub groups: Vec<String>,
    pub summary_html: String,
}

/// Parse `mplus_topics_<date>.xml`, keeping English topics.
pub fn parse_topics(xml: &str) -> Result<Vec<Topic>> {
    let doc = roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .context("parsing MedlinePlus XML")?;
    let mut out = Vec::new();
    for t in doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("health-topic"))
    {
        if t.attribute("language") != Some("English") {
            continue;
        }
        let (Some(title), Some(url)) = (t.attribute("title"), t.attribute("url")) else {
            continue;
        };
        let text_of = |name: &str| -> Vec<String> {
            t.children()
                .filter(|n| n.has_tag_name(name))
                .filter_map(|n| n.text().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        };
        out.push(Topic {
            title: title.to_string(),
            url: url.to_string(),
            also_called: text_of("also-called"),
            groups: text_of("group"),
            summary_html: text_of("full-summary").join("\n"),
        });
    }
    Ok(out)
}

pub fn topic_markdown(t: &Topic) -> String {
    let mut s = format!("# {}\n\n", t.title);
    if !t.also_called.is_empty() {
        s.push_str(&format!("Also called: {}\n\n", t.also_called.join(", ")));
    }
    s.push_str(&html::to_markdown(
        &format!("<html><body>{}</body></html>", t.summary_html),
        &Options::default(),
    ));
    s
}

/// Find the newest topics XML file linked from the index page.
pub fn latest_xml_url(index_html: &str) -> Option<String> {
    let mut urls: Vec<&str> = index_html
        .split('"')
        .filter(|s| {
            s.starts_with("https://medlineplus.gov/xml/mplus_topics_2") && s.ends_with(".xml")
        })
        .collect();
    urls.sort();
    urls.last().map(|s| s.to_string())
}

pub fn topics(http: &mut Http, w: &mut PackWriter) -> Result<()> {
    let index = http.get_text(XML_INDEX)?;
    let Some(url) = latest_xml_url(&index) else {
        bail!("no mplus_topics_*.xml link on {XML_INDEX}");
    };
    println!("medlineplus: {url}");
    let xml = http.get_text(&url)?;
    for t in parse_topics(&xml)? {
        let slug = t
            .url
            .trim_start_matches("https://medlineplus.gov/")
            .trim_end_matches(".html")
            .to_string();
        let body = topic_markdown(&t);
        w.write(NewArticle {
            slug,
            title: t.title.clone(),
            source_url: t.url.clone(),
            license: "public-domain".into(),
            credit: Some(CREDIT.into()),
            category: t.groups.first().cloned(),
            weight: None,
            original: None,
            body,
        })?;
    }
    Ok(())
}

/// Lab test page links from the index page.
pub fn lab_test_urls(index_html: &str) -> Vec<String> {
    let mut urls: Vec<String> = index_html
        .split('"')
        .filter(|s| {
            s.starts_with("https://medlineplus.gov/lab-tests/")
                && s.len() > LAB_INDEX.len()
                && s.ends_with('/')
                && !s.contains('#')
        })
        .map(String::from)
        .collect();
    urls.sort();
    urls.dedup();
    urls
}

pub fn convert_lab_test(page: &str) -> Option<(String, String)> {
    let title = html::select_text(page, ".page-title h1, h1")?;
    let body = html::to_markdown(
        page,
        &Options {
            roots: &["#mplus-content .main", "#mplus-content"],
            drop: &[
                "#breadcrumbs",
                ".page-actions",
                ".page-info",
                "#mplus-share",
            ],
            stop_headings: &[
                "References",
                "Related Health Topics",
                "Related Medical Tests",
            ],
            images: false,
        },
    );
    if body.trim().len() < 200 {
        return None;
    }
    let body = if body.starts_with("# ") {
        body
    } else {
        format!("# {title}\n\n{body}")
    };
    Some((title, body))
}

pub fn lab_tests(http: &mut Http, w: &mut PackWriter) -> Result<()> {
    let index = http.get_text(LAB_INDEX)?;
    for url in lab_test_urls(&index) {
        let page = match http.get_text(&url) {
            Ok(p) => p,
            Err(e) => {
                w.skipped.push((url, format!("{e:#}")));
                continue;
            }
        };
        let Some((title, body)) = convert_lab_test(&page) else {
            w.skipped.push((url, "no content".into()));
            continue;
        };
        let slug = format!(
            "test-{}",
            url.trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or("test")
        );
        w.write(NewArticle {
            slug,
            title,
            source_url: url,
            license: "public-domain".into(),
            credit: Some(CREDIT.into()),
            category: Some("Medical tests".into()),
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

    fn sample(name: &str) -> String {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/library/samples")
            .join(name);
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn parses_topics_xml() {
        let topics = parse_topics(&sample("medlineplus-topics.xml")).unwrap();
        assert!(!topics.is_empty());
        assert!(
            topics
                .iter()
                .all(|t| t.url.starts_with("https://medlineplus.gov/"))
        );
        let co = topics
            .iter()
            .find(|t| t.title == "Carbon Monoxide Poisoning")
            .expect("CO topic in sample");
        assert!(!co.groups.is_empty());
        let md = topic_markdown(co);
        assert!(md.starts_with("# Carbon Monoxide Poisoning\n"), "{md}");
        assert!(md.contains("odor"), "{md}");
        assert!(!md.contains("<p>"), "{md}");
    }

    #[test]
    fn finds_latest_xml() {
        let html = r#"<a href="https://medlineplus.gov/xml/mplus_topics_2026-11-04.xml">a</a>
            <a href="https://medlineplus.gov/xml/mplus_topics_2026-11-05.xml">b</a>
            <a href="https://medlineplus.gov/xml/mplus_topics_compressed_2026-11-05.zip">c</a>"#;
        assert_eq!(
            latest_xml_url(html).as_deref(),
            Some("https://medlineplus.gov/xml/mplus_topics_2026-11-05.xml")
        );
    }

    #[test]
    fn converts_a_lab_test_page() {
        let (title, body) = convert_lab_test(&sample("medlineplus-lab-test.html")).unwrap();
        assert!(title.contains("Complete Blood Count"), "{title}");
        assert!(body.contains("## What is it used for?"), "{body}");
        assert!(!body.contains("Related Medical Tests"), "{body}");
    }
}
