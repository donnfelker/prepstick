//! Upstream fetchers. Not built yet: they are a later wave.
//!
//! Each fetcher will write one pack folder in the input format documented in
//! `prepstick_library::build` (a `pack.toml` plus one markdown file per article with
//! front matter), so `library-build build` can index it. Every fetched article must
//! carry its real source URL and license, and pass `build::validate_article`
//! (exclusion checks, credit lines). Planned:
//!
//! | source | what | license | notes |
//! |---|---|---|---|
//! | `fema` | FEMA guides, US military manuals (FM 21-76, first aid) | public-domain | PDF to text |
//! | `ready-gov` | Ready.gov pages | public-domain | HTML main content to markdown |
//! | `cdc` | CDC emergency pages | public-domain | cdc.gov blocks plain curl; needs a browser-like fetch or the CDC content API |
//! | `epa`, `usda` | EPA water, USDA canning guide | public-domain | |
//! | `medlineplus` | health topic summaries, test information | public-domain | credit line required; skip `/ency/` and `/druginfo/meds/` |
//! | `dailymed` | FDA drug labels, common drugs only | public-domain | |
//! | `zim` | WikiMed, Wikipedia top articles from Kiwix ZIM | CC-BY-SA | credit "Wikipedia contributors"; never "zimgit" collections |

use std::path::Path;

use anyhow::{Result, bail};

pub fn fetch(source: &str, _out: &Path) -> Result<()> {
    bail!(
        "fetching {source} is not built yet. Write pack folders by hand for now (see fixtures/library/seed)."
    )
}
