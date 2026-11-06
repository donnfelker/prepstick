//! `library-build`: builds the bundled library from pack folders.
//!
//! ```text
//! library-build build --out dev-stick/library fixtures/library/seed [more packs...]
//! library-build check fixtures/library/seed
//! ```
//!
//! The input format and output layout are documented in `prepstick_library::build`.
//! Fetchers for the real upstream sources (FEMA, CDC, Ready.gov, MedlinePlus,
//! DailyMed, Kiwix ZIM) are a later wave; see `fetch.rs`.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use prepstick_library::build;

mod fetch;

#[derive(Parser)]
#[command(
    name = "library-build",
    about = "Build Prep Stick library packs and the search index"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build `<out>/index/library.sqlite`, `<out>/packs/<pack>-<date>/`, and `<out>/LICENSES.md`.
    Build {
        /// Output folder (the stick's `library/` folder).
        #[arg(long)]
        out: PathBuf,
        /// Pack folders, each with a pack.toml or pack.json and *.md articles.
        #[arg(required = true)]
        packs: Vec<PathBuf>,
    },
    /// Parse and check pack folders without writing anything.
    Check {
        #[arg(required = true)]
        packs: Vec<PathBuf>,
    },
    /// Fetch an upstream source into a pack folder (not built yet).
    Fetch {
        /// Source name, for example: fema, cdc, ready-gov, medlineplus, dailymed, zim.
        source: String,
        #[arg(long)]
        out: PathBuf,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Build { out, packs } => {
            let report = build::build_library(&packs, &out)?;
            println!("{}", report.summary());
            println!("index: {}", report.index.display());
            println!("licenses: {}", report.licenses.display());
        }
        Command::Check { packs } => {
            for dir in &packs {
                let p = build::load_pack(dir)?;
                println!("{}: {} articles, ok", p.manifest.id, p.articles.len());
            }
        }
        Command::Fetch { source, out } => fetch::fetch(&source, &out)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn builds_the_seed_fixture() {
        let seed = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library/seed");
        let out = tempfile::tempdir().unwrap();
        let report = build::build_library(&[seed], out.path()).unwrap();
        assert!(report.index.is_file());
        assert!(out.path().join("packs/seed-2026-11-05/pack.toml").is_file());
        let lic = std::fs::read_to_string(out.path().join("LICENSES.md")).unwrap();
        assert!(lic.contains("https://www.ready.gov/water"));
        assert!(lic.contains("Courtesy of MedlinePlus from the National Library of Medicine"));

        let lib = prepstick_library::Library::open(&report.index, &out.path().join("docs.sqlite"))
            .unwrap();
        let hits = lib
            .search("how much bleach per gallon of water", 5)
            .unwrap();
        assert!(!hits.is_empty());
        assert!(hits.iter().any(
            |h| h.article_id == "epa-emergency-disinfection-drinking-water"
                || h.article_id == "ready-gov-water"
        ));
    }
}
