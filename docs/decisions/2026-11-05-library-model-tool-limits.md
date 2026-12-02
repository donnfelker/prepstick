# Model tool output limits and citation rules

- Date: 2026-11-05
- Status: accepted

## Decision

`search_library` returns at most 5 passages, at most 2 per article, each cut to 500 characters, with article id and passage number. `read_article(id, passage?)` returns up to 6,000 characters, centred on the requested passage when the article is longer. Only `read_article` and `show_article` count as opened for Sources; search never does. `read_article` takes an optional `passage` argument beyond the spec's `read_article(id)`. Tool arguments are parsed leniently (double-encoded JSON, code fences, single quotes, bare text, alternate key names, `prep://library/<id>#<p>` ids). User document ids are `doc-` plus 12 hex digits of the SHA-256 of the file name, so citations survive re-indexing.

## Why

Small models have 8k-token contexts; 5 short hits plus one 6,000-character read leave room for the answer. Counting only reads keeps Sources honest: the model can cite only what it actually saw in full.

## Follow-up

Tune limits after the Phase 3 eval with real models.
