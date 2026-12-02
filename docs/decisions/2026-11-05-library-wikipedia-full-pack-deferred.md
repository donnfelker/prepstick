# Wikipedia Full pack: ZIM path proven on a small ZIM, full build deferred

- Date: 2026-11-05
- Status: accepted

## Decision

`library-build fetch wikipedia --zim <file>` uses the same ZIM path as WikiMed. It was proven on `wikipedia_en_100_2026-08.zim` (318 MB, 100 articles). The full `wikipedia_en_top1m_nopic_2026-04.zim` (16 GB) was not downloaded. The exact command to build the Full pack later is in `docs/library-sources.md`.

## Why

The task scope said not to download the full ZIM. Two things also need work before a Full build is practical:

- `build::build_library` loads every article body into memory before indexing. For roughly 900,000 articles (estimated 12 to 15 GB of text) that needs a streaming builder.
- The build copies every article's markdown into `packs/<pack>-<date>/` and also stores the passage text in the index, so text is on the stick twice. For Essentials that costs about 1 GB; for Full it would cost the size of the text again. A single folder of 900,000 files is also slow on exFAT.

## Follow-up

Before building Full: make `build_library` stream articles (parse, index, drop), and decide whether `packs/` should hold the markdown or only `pack.toml`, since the reader view reads passages from the index.
