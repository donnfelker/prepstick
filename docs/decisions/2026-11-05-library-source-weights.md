# Search weights by source

- Date: 2026-11-05
- Status: accepted

## Decision

Relevance is `-bm25 * weight`. Official sources (.gov, .mil, which includes MedlinePlus) default to 1.5, encyclopedia and other content to 1.0, user documents to 1.25. A pack article can set `weight` in its front matter to override. Each database is searched with a 4x oversampled BM25 candidate set before weighting, then results from both databases are merged by score.

## Why

The spec asks for official sources to rank above encyclopedia content. A multiplier keeps BM25 order inside one source and only tips close calls. User documents get a small boost because the user added them on purpose. Oversampling keeps the weighting from being limited to the raw BM25 top N while avoiding a full sort over every match on a large index.

## Follow-up

Tune the numbers against the Phase 3 eval questions.
