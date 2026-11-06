# Library fetch tooling: curl, pdftotext, and libzim at build time only

- Date: 2026-11-05
- Status: accepted

## Decision

`library-build fetch <source> --out <pack dir>` downloads with the system `curl` (subprocess), converts PDFs with poppler's `pdftotext`, and reads Kiwix ZIM files with the official `libzim` Python bindings in a throwaway venv under `tools/library-build/out/venv` (`scripts/zim_dump.py` streams one JSON line per article). HTML is converted to markdown in Rust with `scraper`; MedlinePlus XML is parsed with `roxmltree`. These two crates are dependencies of `tools/library-build` only. Every response is cached under `tools/library-build/out/cache/` by URL hash, requests are sequential with a 0.6 second pause, curl retries transient errors 4 times with a 5 second delay (not 404s), and the User-Agent names the project.

Several fetchers write into one pack folder. Each owns an id prefix (`army-`, `fema-`, `usda-`, `ready-gov-`, `epa-`, `cdc-`, `dailymed-`, `wikimed-`, `medlineplus-`, `wikipedia-`) and clears only its own files, so one source can be re-fetched alone. Every article is checked with `build::validate_article` before it is written and round-tripped through the real front matter parser.

PDF manuals are split into one article per chapter or appendix. Running headers and footers (lines repeated at page edges on at least a fifth of the pages), page numbers, and table of contents leader lines are removed; wrapped lines are joined; Wingdings and Unicode bullets become list items.

## Why

The workspace bans TLS crates (cargo-deny), so a Rust HTTPS client is not allowed even in a build tool, and curl is on every build machine. A Rust ZIM reader would need zstd and xz cluster decoding and is not maintained as well as libzim; Python runs only on the build machine, and nothing from it ships. `pdftotext` keeps reading order on two-column manuals better than `pdf-extract`. Per-chapter articles make citations point at the right part of a 200-page manual.

## Follow-up

The builder (`build::build_library`) holds every article body in memory. That is fine for Essentials (about 1 GB of text) but not for the Full pack; see `2026-11-05-library-wikipedia-full-pack-deferred.md`.
