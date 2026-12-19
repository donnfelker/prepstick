//! `library-build fetch <source> --out <pack dir>`: download one upstream source and
//! write its articles into a pack folder (see `pack.rs`). Sources, licenses, and
//! what was skipped are documented in `docs/library-sources.md`.
//!
//! | source | what | license |
//! |---|---|---|
//! | `army` | ATP 3-50.21, ATP 4-02.11 (PDF, per chapter) | public-domain |
//! | `fema` | FEMA "Are You Ready?" (PDF) | public-domain |
//! | `usda` | USDA Complete Guide to Home Canning, 2015 (PDF) | public-domain |
//! | `peace-corps` | Peace Corps R0025, R0084, R0041: vegetable gardening, soil and water conservation, rabbits (PDF, per chapter, original PDFs) | public-domain |
//! | `usda-garden` | USDA AIB 409, Growing Your Own Vegetables, 1977 (scanned PDF, per chapter, original PDF) | public-domain |
//! | `ready-gov` | Ready.gov preparedness pages | public-domain |
//! | `epa` | EPA water, air, mold, and disaster pages | public-domain |
//! | `cdc` | CDC pages through the content syndication API | public-domain |
//! | `first-aid` | bystander first aid and emergency water pages from CDC and NHLBI (`sources::FIRST_AID`) | public-domain |
//! | `medlineplus` | health topics (bulk XML) and medical tests | public-domain, credit line |
//! | `dailymed` | FDA labels for `data/common-drugs.txt` (openFDA) | public-domain |
//! | `wikimed`, `wikipedia` | Kiwix ZIM file given with `--zim` | CC-BY-SA-4.0 |
//! | `gutenberg` | pre-1931 books in `data/self-reliance-books.json`, for the `self-reliance` pack | public-domain |

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Result, bail};

use crate::http::Http;
use crate::pack::PackWriter;
use crate::{dailymed, gov, gutenberg, medlineplus, sources, zim};

pub const SOURCES: &[&str] = &[
    "army",
    "fema",
    "usda",
    "peace-corps",
    "usda-garden",
    "ready-gov",
    "epa",
    "cdc",
    "first-aid",
    "medlineplus",
    "dailymed",
    "wikimed",
    "wikipedia",
    "gutenberg",
];

pub struct FetchArgs {
    pub source: String,
    pub out: PathBuf,
    pub pack: String,
    pub pack_name: String,
    pub date: String,
    pub zim: Option<PathBuf>,
    pub limit: usize,
    pub work: PathBuf,
    /// Leave out the pictures of HTML pages.
    pub no_images: bool,
    /// Pack folders whose articles' source URLs a ZIM fetch skips.
    pub skip_urls_in: Vec<PathBuf>,
    /// gutenberg: print each text's SHA-256 for the source list.
    pub record_hashes: bool,
}

/// Default work folder (downloads cache, venv): `tools/library-build/out`.
pub fn default_work_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("out")
}

pub fn fetch(a: &FetchArgs) -> Result<()> {
    if !a.skip_urls_in.is_empty() && !matches!(a.source.as_str(), "wikimed" | "wikipedia") {
        bail!("--skip-urls-in works only with wikimed and wikipedia");
    }
    if !SOURCES.contains(&a.source.as_str()) {
        bail!(
            "unknown source {:?}. Sources: {}",
            a.source,
            SOURCES.join(", ")
        );
    }
    if a.source == "gutenberg" && a.pack != gutenberg::PACK {
        bail!(
            "gutenberg books go in the {} pack (--pack {} --pack-name \"{}\"); its citations are marked historical by that id",
            gutenberg::PACK,
            gutenberg::PACK,
            gutenberg::PACK_NAME
        );
    }
    // Project Gutenberg asks for a low request rate: two seconds between books.
    let delay = if a.source == "gutenberg" { 2_000 } else { 600 };
    let mut http = Http::new(&a.work.join("cache"), Duration::from_millis(delay))?;
    let mut w = PackWriter::open(&a.out, &a.pack, &a.pack_name, &a.date, &a.source)?;
    w.keep_images = !a.no_images;
    match a.source.as_str() {
        "army" => gov::manuals(&mut http, &mut w, sources::MILITARY)?,
        "fema" => gov::manuals(&mut http, &mut w, sources::FEMA)?,
        "usda" => gov::usda(&mut http, &mut w)?,
        "peace-corps" => gov::manuals(&mut http, &mut w, sources::PEACE_CORPS)?,
        "usda-garden" => gov::manuals(&mut http, &mut w, sources::USDA_GARDEN)?,
        "ready-gov" => gov::ready_gov(&mut http, &mut w)?,
        "epa" => gov::epa(&mut http, &mut w)?,
        "cdc" => gov::cdc(&mut http, &mut w)?,
        "first-aid" => gov::first_aid(&mut http, &mut w)?,
        "medlineplus" => {
            medlineplus::topics(&mut http, &mut w)?;
            medlineplus::lab_tests(&mut http, &mut w)?;
        }
        "dailymed" => dailymed::fetch(&mut http, &mut w)?,
        "gutenberg" => gutenberg::fetch(&mut http, &mut w, a.record_hashes)?,
        "wikimed" | "wikipedia" => {
            let Some(z) = &a.zim else {
                bail!(
                    "{} needs --zim <file.zim> (download it from https://download.kiwix.org/zim/wikipedia/)",
                    a.source
                );
            };
            let flavor = if a.source == "wikimed" {
                zim::Flavor::WikiMed
            } else {
                zim::Flavor::Wikipedia
            };
            let mut skip = std::collections::HashSet::new();
            for d in &a.skip_urls_in {
                let p = prepstick_library::build::load_pack_lean(d)?;
                skip.extend(p.articles.into_iter().map(|(_, x)| x.source_url));
            }
            if !skip.is_empty() {
                println!(
                    "zim: skipping articles already in {} ({} URLs)",
                    a.skip_urls_in
                        .iter()
                        .map(|d| d.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                    skip.len()
                );
            }
            zim::fetch(z, &a.work, flavor, a.limit, &skip, &mut w)?;
        }
        _ => unreachable!(),
    }
    w.report(&a.source);
    Ok(())
}
