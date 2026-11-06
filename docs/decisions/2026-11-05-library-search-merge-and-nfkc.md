# Search: comparable scores across databases, and NFKC text

- Date: 2026-11-05
- Status: accepted

## Decision

`Library::search_with` no longer merges raw `-bm25 * weight` scores from the bundled index and the documents index. Each hit's score is `weight * coverage * (0.5 + 0.5 * relevance / best)`:

- `coverage` is the share of the query's search words (stopwords dropped, prefix match for words of 4+ characters, same rules as the MATCH expression) found in the passage or its title.
- `relevance / best` is BM25 scaled so the best hit in each database is 1.0.
- `weight` is the source weight (official 1.5, documents 1.25, other 1.0).

Matching user documents also keep at least `limit / 3` places (rounded up) when they have that many hits. One article holds at most two places in a result list while other articles match; extra passages fill the list only when too few articles matched.

Each database's BM25 candidate pool is now `max(10 * limit, 100)` passages (was `max(4 * limit, 20)`, see `2026-11-05-library-source-weights.md`), and up to `4 * limit` weighted rows come back from each database before merging. US government works hosted off .gov (Army manuals on archive.org, the USDA canning guide on nchfp.uga.edu) set `weight: 1.5` in their front matter.

Every title, passage, and query is normalized with Unicode NFKC (`schema::normalize_text`, crate `unicode-normalization`), so PDF ligatures such as U+FB01 match plain typing. The documents index records `text_normalization = nfkc` in `meta`; an index without it has its rows cleared on open, and the next `sync_documents` re-indexes every file. The bundled index records the same key at build time.

## Why

BM25 IDF depends on database size, and FTS5 clamps it to 1e-6 when a term is in half the rows, so a small documents index scored about 1e-6 against about 10 for the library and documents never showed up. Per-database max scaling alone ties every top library hit at 1.0, so it still could not tell a document that matches every query word from a library passage that matches some. Coverage is measured the same way in both databases. Rank interleaving lost because it ignores how well each hit matches.

On the real Essentials index, a 20-passage pool left official pages out before weighting (WikiMed's long articles filled it), and one EPA page took all six places for "carbon monoxide". FTS5 scores every match anyway, so the wider pool costs little: queries took 2 to 121 ms warm.

## Follow-up

Tune the blend and the document share against the Phase 3 eval questions.
