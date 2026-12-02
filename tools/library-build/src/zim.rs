//! Kiwix ZIM files (WikiMed, Wikipedia selections) to pack articles.
//!
//! Reading ZIM (zstd/xz clusters, dirents) is done by the official `libzim` Python
//! bindings in a throwaway venv under `tools/library-build/out/venv`, through
//! `scripts/zim_dump.py`, which streams one JSON line per article. This tool converts
//! each article's HTML to markdown in parallel and writes it with its Wikipedia URL
//! and CC BY-SA attribution. Nothing from Python ships on the stick.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;

use anyhow::{Context, Result, bail};
use scraper::{Html, Selector};
use serde::Deserialize;

use crate::html::{self, Options};
use crate::pack::{NewArticle, PackWriter};

pub const LICENSE: &str = "CC-BY-SA-4.0";
/// Articles with less text than this (stubs, disambiguation pages) are skipped.
const MIN_CHARS: usize = 400;

#[derive(Debug, Deserialize)]
pub struct ZimArticle {
    pub path: String,
    pub title: String,
    #[serde(default)]
    pub categories: Vec<String>,
    pub html: String,
}

/// How a ZIM's articles are named and grouped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// WikiMed: categories from the infobox specialty or WikiProject Medicine tags.
    WikiMed,
    /// General Wikipedia: every article in "Encyclopedia".
    Wikipedia,
}

const DROP: &[&str] = &[
    "sup.reference",
    ".mw-ref",
    ".reflist",
    ".references",
    ".refbegin",
    ".navbox",
    ".navbox-styles",
    ".vertical-navbox",
    ".hatnote",
    ".metadata",
    ".ambox",
    ".mw-editsection",
    ".noprint",
    ".thumb",
    ".gallery",
    ".sistersitebox",
    ".side-box",
    ".portalbox",
    "#toc",
    ".toc",
    ".mw-empty-elt",
    ".shortdescription",
    ".mw-cite-backlink",
    ".mwe-math-element",
    ".mw-kartographer-maplink",
    ".infobox-image",
    "[role=note]",
    "#contentSub",
    "#mw-content-subtitle",
];

const STOP: &[&str] = &[
    "References",
    "External links",
    "Further reading",
    "See also",
    "Notes",
    "Bibliography",
    "Sources",
    "Citations",
    "Footnotes",
    "Notes and references",
];

/// `https://en.wikipedia.org/wiki/<path>` with unsafe characters percent-encoded.
pub fn wikipedia_url(path: &str) -> String {
    let mut s = String::from("https://en.wikipedia.org/wiki/");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~()!*,;:@/".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// Medical specialties used as WikiMed categories, with spelling variants.
/// (lowercase variant, category)
const SPECIALTIES: &[(&str, &str)] = &[
    ("emergency medicine", "Emergency medicine"),
    ("wilderness medicine", "Emergency medicine"),
    ("critical care medicine", "Critical care medicine"),
    ("intensive care medicine", "Critical care medicine"),
    ("infectious disease", "Infectious disease"),
    ("infectious diseases", "Infectious disease"),
    ("tropical medicine", "Infectious disease"),
    ("dermatology", "Dermatology"),
    ("neurology", "Neurology"),
    ("neurosurgery", "Neurosurgery"),
    ("oncology", "Oncology"),
    ("endocrinology", "Endocrinology"),
    ("ophthalmology", "Ophthalmology"),
    ("gastroenterology", "Gastroenterology"),
    ("hepatology", "Gastroenterology"),
    ("psychiatry", "Psychiatry"),
    ("clinical psychology", "Psychiatry"),
    ("cardiology", "Cardiology"),
    ("cardiac surgery", "Cardiology"),
    ("hematology", "Hematology"),
    ("haematology", "Hematology"),
    ("rheumatology", "Rheumatology"),
    ("urology", "Urology"),
    ("pulmonology", "Pulmonology"),
    ("respiratory medicine", "Pulmonology"),
    ("pulmonary medicine", "Pulmonology"),
    ("orthopedics", "Orthopedics"),
    ("orthopedic", "Orthopedics"),
    ("orthopaedics", "Orthopedics"),
    ("orthopedic surgery", "Orthopedics"),
    ("pediatrics", "Pediatrics"),
    ("paediatrics", "Pediatrics"),
    ("neonatology", "Pediatrics"),
    ("gynecology", "Obstetrics and gynecology"),
    ("gynaecology", "Obstetrics and gynecology"),
    ("obstetrics", "Obstetrics and gynecology"),
    ("obstetrics and gynecology", "Obstetrics and gynecology"),
    ("obstetrics and gynaecology", "Obstetrics and gynecology"),
    ("nephrology", "Nephrology"),
    ("immunology", "Immunology"),
    ("allergy and immunology", "Immunology"),
    ("dentistry", "Dentistry"),
    ("otorhinolaryngology", "Otorhinolaryngology"),
    ("otolaryngology", "Otorhinolaryngology"),
    ("general surgery", "Surgery"),
    ("surgery", "Surgery"),
    ("plastic surgery", "Surgery"),
    ("vascular surgery", "Surgery"),
    ("toxicology", "Toxicology"),
    ("medical toxicology", "Toxicology"),
    ("medical genetics", "Medical genetics"),
    ("genetics", "Medical genetics"),
    ("clinical genetics", "Medical genetics"),
    ("family medicine", "Family medicine"),
    ("general practice", "Family medicine"),
    ("geriatrics", "Geriatrics"),
    ("sports medicine", "Sports medicine"),
    ("anesthesiology", "Anesthesiology"),
    ("anaesthesiology", "Anesthesiology"),
    ("occupational medicine", "Occupational medicine"),
    ("physical medicine and rehabilitation", "Rehabilitation"),
    ("nutrition", "Nutrition"),
];

/// Fallback groups from the page's own Wikipedia categories: (words, category).
/// A rule matches when one of its words is a whole word of a page category.
const CATEGORY_RULES: &[(&[&str], &str)] = &[
    (
        &["bacteria", "viruses", "fungi", "protozoa", "helminths"],
        "Microorganisms",
    ),
    (
        &[
            "drugbox",
            "drugboxes",
            "drugs",
            "medications",
            "antibiotics",
            "vaccines",
            "analgesics",
        ],
        "Drugs and medicines",
    ),
    (
        &[
            "diseases",
            "disorders",
            "syndromes",
            "infections",
            "injuries",
            "poisoning",
            "emergencies",
            "symptoms",
            "conditions",
            "wounds",
            "cancers",
        ],
        "Diseases and conditions",
    ),
    (
        &[
            "bones",
            "muscles",
            "anatomy",
            "organs",
            "arteries",
            "veins",
            "glands",
            "ligaments",
            "tendons",
        ],
        "Anatomy",
    ),
    (
        &[
            "surgical",
            "procedures",
            "tests",
            "diagnosis",
            "imaging",
            "therapies",
        ],
        "Procedures and tests",
    ),
    (
        &["vitamins", "nutrients", "nutrition", "dietary"],
        "Nutrition",
    ),
    (
        &[
            "hormones",
            "proteins",
            "enzymes",
            "genes",
            "receptors",
            "neurotransmitters",
        ],
        "Biology",
    ),
    (
        &[
            "chembox",
            "chemicals",
            "compounds",
            "hydrocarbons",
            "solvents",
            "carcinogens",
        ],
        "Chemicals",
    ),
    (
        &["births", "deaths", "physicians", "nurses", "people"],
        "People",
    ),
];

fn specialty(name: &str) -> Option<&'static str> {
    let l = name.trim().to_lowercase();
    SPECIALTIES.iter().find(|(v, _)| *v == l).map(|(_, c)| *c)
}

/// WikiMed category: the infobox "Specialty" (first value, normalized to
/// [`SPECIALTIES`]), else the WikiProject Medicine task force tag ("Wikipedia
/// emergency medicine articles ready to translate"), else a group from the page's
/// Wikipedia categories ([`CATEGORY_RULES`]), else "Encyclopedia".
pub fn wikimed_category(doc: &Html, categories: &[String]) -> String {
    if let (Ok(row), Ok(th), Ok(td)) = (
        Selector::parse(".infobox tr"),
        Selector::parse("th"),
        Selector::parse("td"),
    ) {
        for r in doc.select(&row) {
            let head = r
                .select(&th)
                .next()
                .map(|h| html::collapse(&h.text().collect::<String>()));
            if head.as_deref() == Some("Specialty")
                && let Some(d) = r.select(&td).next()
            {
                let v = html::collapse(&d.text().collect::<String>());
                for part in v.split([',', ';', '\n', '/']) {
                    let p = part
                        .trim()
                        .trim_end_matches(|c: char| c == ']' || c.is_ascii_digit() || c == '[')
                        .trim();
                    if let Some(c) = specialty(p) {
                        return c.into();
                    }
                }
            }
        }
    }
    for c in categories {
        if let Some(x) = c
            .strip_prefix("Wikipedia ")
            .and_then(|r| r.strip_suffix(" articles ready to translate"))
            && let Some(s) = specialty(x)
        {
            return s.into();
        }
    }
    let words: Vec<Vec<String>> = categories
        .iter()
        .filter(|c| !c.contains("Wikipedia") && !c.contains("Articles") && !c.contains("articles"))
        .map(|c| {
            c.split(|ch: char| !ch.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(str::to_lowercase)
                .collect()
        })
        .collect();
    for (keys, cat) in CATEGORY_RULES {
        if words
            .iter()
            .any(|ws| ws.iter().any(|w| keys.contains(&w.as_str())))
        {
            return (*cat).into();
        }
    }
    "Encyclopedia".into()
}

/// Convert one ZIM article. `None` for stubs and pages with no text.
pub fn convert(a: &ZimArticle, flavor: Flavor, source_note: &str) -> Option<NewArticle> {
    let wrapped = format!("<html><body>{}</body></html>", a.html);
    let doc = Html::parse_document(&wrapped);
    let category = match flavor {
        Flavor::WikiMed => wikimed_category(&doc, &a.categories),
        Flavor::Wikipedia => "Encyclopedia".into(),
    };
    drop(doc);
    let body = html::to_markdown(
        &wrapped,
        &Options {
            roots: &[".mw-parser-output", "#mw-content-text"],
            drop: DROP,
            stop_headings: STOP,
            images: false,
        },
    );
    if body.chars().filter(|c| c.is_alphabetic()).count() < MIN_CHARS {
        return None;
    }
    let title = prepstick_library::build::clean_title(&html::collapse(&a.title.replace('_', " ")));
    let body = format!("# {title}\n\n{body}");
    Some(NewArticle {
        slug: a.path.clone(),
        title: title.clone(),
        source_url: wikipedia_url(&a.path),
        license: LICENSE.into(),
        credit: Some(format!(
            "Wikipedia contributors, \"{title}\", Wikipedia, The Free Encyclopedia, CC BY-SA 4.0 ({source_note}). Converted to plain text."
        )),
        category: Some(category),
        weight: None,
        original: None,
        body,
    })
}

/// The venv python, created with libzim on first use.
pub fn python(out_dir: &Path) -> Result<PathBuf> {
    let venv = out_dir.join("venv");
    let py = venv.join("bin/python");
    if py.is_file() {
        return Ok(py);
    }
    let ok = Command::new("python3")
        .args(["-m", "venv"])
        .arg(&venv)
        .status()
        .context("running python3 -m venv")?
        .success();
    if !ok {
        bail!("could not create {}", venv.display());
    }
    let ok = Command::new(&py)
        .args(["-m", "pip", "install", "--quiet", "libzim"])
        .status()?
        .success();
    if !ok {
        bail!("pip install libzim failed");
    }
    Ok(py)
}

/// Sources the library refuses, matched in a ZIM's metadata (lowercase).
const EXCLUDED_SOURCES: &[(&str, &str)] = &[
    ("wikihow", "wikiHow is excluded (non-commercial license)"),
    ("ifixit", "iFixit is excluded"),
    ("appropedia", "Appropedia is excluded"),
    ("zimgit", "Kiwix zimgit collections are excluded"),
];

/// Metadata fields searched for excluded sources.
const SOURCE_FIELDS: &[&str] = &[
    "Title",
    "Creator",
    "Publisher",
    "Source",
    "Name",
    "Description",
    "Tags",
];

/// Check a ZIM's metadata before anything is converted. Refuses excluded sources
/// (wikiHow, iFixit, Appropedia, zimgit) named in any source field, any
/// non-commercial license, and any ZIM whose content is not English Wikipedia: every
/// article gets an `en.wikipedia.org` URL and a CC BY-SA credit, so that has to be
/// true of the content.
pub fn check_metadata(meta: &BTreeMap<String, String>, file: &str) -> Result<()> {
    let get = |k: &str| meta.get(k).map(|v| v.trim()).unwrap_or("");
    for field in SOURCE_FIELDS {
        let v = get(field).to_lowercase();
        if let Some((_, why)) = EXCLUDED_SOURCES.iter().find(|(w, _)| v.contains(w)) {
            bail!("{why}: {file} ({field}: {})", get(field));
        }
    }
    let license = get("License");
    if !license.is_empty() {
        if prepstick_library::build::is_non_commercial(license) {
            bail!("{file}: non-commercial (NC) licenses cannot ship (License: {license})");
        }
        let l = license.to_ascii_lowercase().replace([' ', '_'], "-");
        if !l.contains("by-sa") {
            bail!(
                "{file}: License is \"{license}\", not CC BY-SA, so the Wikipedia CC BY-SA credit would be wrong"
            );
        }
    }
    let source = get("Source")
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_lowercase();
    let language = get("Language").to_lowercase();
    let english = language.is_empty() || language == "en" || language == "eng";
    let wikipedia = if source.is_empty() {
        get("Creator").to_lowercase().contains("wikipedia")
    } else {
        source == "en.wikipedia.org"
    };
    if !wikipedia || !english {
        bail!(
            "{file} is not English Wikipedia (Source: \"{}\", Creator: \"{}\", Language: \"{}\"); only en.wikipedia.org ZIMs are supported, since articles get en.wikipedia.org links and CC BY-SA credits",
            get("Source"),
            get("Creator"),
            get("Language")
        );
    }
    Ok(())
}

/// The ZIM's metadata, read with the Python dumper.
fn read_metadata(py: &Path, script: &Path, zim: &Path) -> Result<BTreeMap<String, String>> {
    let out = Command::new(py)
        .arg(script)
        .arg("--metadata")
        .arg(zim)
        .output()
        .context("running zim_dump.py --metadata")?;
    if !out.status.success() {
        bail!(
            "zim_dump.py --metadata failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    serde_json::from_slice(&out.stdout).context("parsing ZIM metadata")
}

/// Stream a ZIM through the Python dumper and write every article.
pub fn fetch(
    zim: &Path,
    out_dir: &Path,
    flavor: Flavor,
    limit: usize,
    skip_urls: &std::collections::HashSet<String>,
    w: &mut PackWriter,
) -> Result<()> {
    if zim
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("zimgit")
    {
        bail!("Kiwix zimgit collections are excluded: {}", zim.display());
    }
    let py = python(out_dir)?;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/zim_dump.py");
    let meta = read_metadata(&py, &script, zim)?;
    check_metadata(&meta, &zim.display().to_string())?;
    println!(
        "zim: {} ({}, source {})",
        meta.get("Title").map(String::as_str).unwrap_or("untitled"),
        meta.get("Name").map(String::as_str).unwrap_or("no name"),
        meta.get("Source")
            .map(String::as_str)
            .unwrap_or("not given")
    );
    let note = format!(
        "via Kiwix {}",
        zim.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .max(2)
        - 1;
    // One Python reader keeps up with WikiMed but not with a 16 GB ZIM, so large
    // files are read by several, each over its own range of entries. With a limit
    // one reader keeps "the first N articles" meaningful.
    let shards = if limit > 0 || std::fs::metadata(zim)?.len() < (2 << 30) {
        1
    } else {
        (threads / 2).clamp(1, 6)
    };
    let mut children = Vec::new();
    let mut outputs = Vec::new();
    for shard in 0..shards {
        let mut child = Command::new(&py)
            .arg(&script)
            .arg(zim)
            .arg(limit.to_string())
            .arg(shard.to_string())
            .arg(shards.to_string())
            .stdout(Stdio::piped())
            .spawn()
            .context("starting zim_dump.py")?;
        outputs.push(child.stdout.take().context("no stdout")?);
        children.push(child);
    }
    if shards > 1 {
        println!("zim: reading with {shards} processes");
    }

    let (line_tx, line_rx) = mpsc::sync_channel::<String>(threads * 4);
    let line_rx = std::sync::Arc::new(std::sync::Mutex::new(line_rx));
    let (art_tx, art_rx) = mpsc::sync_channel::<Option<NewArticle>>(threads * 4);
    let mut errors = 0usize;
    let mut duplicates = 0usize;
    std::thread::scope(|s| -> Result<()> {
        for stdout in outputs {
            let line_tx = line_tx.clone();
            s.spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if line_tx.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        drop(line_tx);
        for _ in 0..threads {
            let rx = line_rx.clone();
            let tx = art_tx.clone();
            let note = note.clone();
            s.spawn(move || {
                loop {
                    let line = match rx.lock().map(|r| r.recv()) {
                        Ok(Ok(l)) => l,
                        _ => break,
                    };
                    let art = serde_json::from_str::<ZimArticle>(&line)
                        .ok()
                        .and_then(|a| convert(&a, flavor, &note));
                    if tx.send(art).is_err() {
                        break;
                    }
                }
            });
        }
        drop(art_tx);
        let mut seen = 0usize;
        for art in art_rx {
            seen += 1;
            match art {
                Some(a) if skip_urls.contains(&a.source_url) => duplicates += 1,
                Some(a) => {
                    w.write(a)?;
                }
                None => errors += 1,
            }
            if seen.is_multiple_of(5000) {
                println!("zim: {seen} articles read, {} written", w.written);
            }
        }
        Ok(())
    })?;
    for mut child in children {
        let status = child.wait()?;
        if !status.success() {
            bail!("zim_dump.py failed ({status})");
        }
    }
    println!("zim: {errors} stubs or unreadable pages skipped");
    if !skip_urls.is_empty() {
        println!("zim: {duplicates} articles skipped as already in another pack");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> BTreeMap<String, String> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/library/samples")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn metadata_accepts_wikimed() {
        // Copied from wikipedia_en_medicine_nopic_2026-10.zim.
        check_metadata(&fixture("zim-metadata-wikimed.json"), "wikimed.zim").unwrap();
    }

    #[test]
    fn metadata_refuses_excluded_sources_and_other_content() {
        let base = fixture("zim-metadata-wikimed.json");
        let with = |k: &str, v: &str| {
            let mut m = base.clone();
            m.insert(k.into(), v.into());
            check_metadata(&m, "x.zim").unwrap_err().to_string()
        };
        // A renamed file cannot hide where the content came from.
        let m = fixture("zim-metadata-wikihow.json");
        let e = check_metadata(&m, "medicine.zim").unwrap_err().to_string();
        assert!(e.contains("wikiHow"), "{e}");
        assert!(with("Publisher", "iFixit").contains("iFixit"));
        assert!(with("Creator", "Appropedia").contains("Appropedia"));
        assert!(with("Name", "zimgit-post-disaster_en").contains("zimgit"));
        assert!(with("License", "CC BY-NC-SA 4.0").contains("non-commercial"));
        assert!(with("License", "CC BY 4.0").contains("not CC BY-SA"));
        assert!(with("Source", "www.example.org").contains("not English Wikipedia"));
        assert!(with("Language", "fra").contains("not English Wikipedia"));
        let mut no_source = base.clone();
        no_source.remove("Source");
        no_source.insert("Creator".into(), "Some Wiki".into());
        assert!(check_metadata(&no_source, "x.zim").is_err());
        // A CC BY-SA License field is fine.
        let mut m = base.clone();
        m.insert("License".into(), "CC-BY-SA-4.0".into());
        check_metadata(&m, "x.zim").unwrap();
    }

    #[test]
    fn urls() {
        assert_eq!(
            wikipedia_url("Ménière's_disease"),
            "https://en.wikipedia.org/wiki/M%C3%A9ni%C3%A8re%27s_disease"
        );
        assert_eq!(
            wikipedia_url("Hypothermia"),
            "https://en.wikipedia.org/wiki/Hypothermia"
        );
    }

    #[test]
    fn converts_a_wikimed_article() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/library/samples/wikimed-hypothermia.jsonl");
        let line = std::fs::read_to_string(p).unwrap();
        let a: ZimArticle = serde_json::from_str(line.lines().next().unwrap()).unwrap();
        let n = convert(&a, Flavor::WikiMed, "via Kiwix test.zim").unwrap();
        assert_eq!(n.title, "Hypothermia");
        assert_eq!(n.category.as_deref(), Some("Critical care medicine"));
        assert_eq!(n.license, "CC-BY-SA-4.0");
        assert!(
            n.credit
                .as_deref()
                .unwrap()
                .contains("Wikipedia contributors")
        );
        assert!(n.body.starts_with("# Hypothermia\n"), "{}", &n.body[..200]);
        assert!(n.body.contains("## Signs and symptoms"), "{}", n.body);
        assert!(!n.body.contains("[1]"), "reference marks kept");
        assert!(!n.body.contains("## References"));
        let w = convert(&a, Flavor::Wikipedia, "x").unwrap();
        assert_eq!(w.category.as_deref(), Some("Encyclopedia"));
    }

    #[test]
    fn task_force_category_fallback() {
        let doc = Html::parse_document("<p>x</p>");
        let cats = vec![
            "Wikipedia medicine articles ready to translate".to_string(),
            "Wikipedia emergency medicine articles ready to translate".to_string(),
        ];
        assert_eq!(wikimed_category(&doc, &cats), "Emergency medicine");
        assert_eq!(wikimed_category(&doc, &[]), "Encyclopedia");
        let cats = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            wikimed_category(&doc, &cats(&["Femur", "Bones of the lower limb"])),
            "Anatomy"
        );
        assert_eq!(
            wikimed_category(
                &doc,
                &cats(&[
                    "Drugboxes which contain changes to watched fields",
                    "Hepatotoxins"
                ])
            ),
            "Drugs and medicines"
        );
        assert_eq!(
            wikimed_category(
                &doc,
                &cats(&["Drugs with no legal status", "Gut flora bacteria"])
            ),
            "Microorganisms"
        );
        assert_eq!(
            wikimed_category(&doc, &cats(&["Influenza", "Airborne diseases"])),
            "Diseases and conditions"
        );
        assert_eq!(
            wikimed_category(&doc, &cats(&["Antibacterial drugs"])),
            "Drugs and medicines"
        );
    }
}
