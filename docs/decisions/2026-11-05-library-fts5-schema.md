# Library index schema: external-content FTS5 over a view

- Date: 2026-11-05
- Status: accepted

## Decision

The bundled index and the documents index share one schema: `articles`, `passages`, `packs`, `meta`, and an FTS5 table `passages_fts(title, text)` with external content from a view that joins passages to their article title. Tokenizer `porter unicode61 remove_diacritics 2`. Ranking is `bm25(passages_fts, 2.0, 1.0)` (title counts twice), multiplied by the article weight. The schema is documented in `crates/library/src/schema.rs`.

## Why

External content stores passage text once (the Full pack is about 20 GB, so a second copy inside FTS5 is too costly) while `snippet()` still works. A contentless table would save the same space but loses snippets. The porter stemmer lets "boiling" match "boil". Deleting a user document needs the FTS5 `'delete'` command with the old values, which the library code does.

## Follow-up

Measure index size and query time on the Full pack in Phase 3.
