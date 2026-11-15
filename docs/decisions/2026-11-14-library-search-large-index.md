# Keyword search on a large index leaves very common words out of the candidate search

- Date: 2026-11-14
- Status: accepted; the "two rarest parts kept" rule is superseded by `2026-11-14-library-search-common-words-only.md`

## Decision

When the bundled index has at least 2,000,000 passages (`COMMON_PRUNE_MIN_PASSAGES`), the BM25 candidate search leaves out every MATCH part (a word, its prefix form, or a quoted phrase) found in more than 1% of the passages (`COMMON_PART_SHARE`). If fewer than 2 parts are left, the 2 rarest are kept (`MIN_KEPT_PARTS`). The left-out words still count where the results are ranked: `Query::coverage` uses every word of the question, and the vector list (hybrid search) uses the whole question.

- An index below the threshold, such as Essentials with or without MedlinePlus (about 480,000 passages), is searched exactly as before.
- Essentials with the Full Wikipedia pack has 11,643,405 passages, so the limit is about 116,000 passages per part. In "tap water is unsafe after the storm. how many drops of bleach per gallon", the parts for "use" (2.3 million passages), "make" (840,000), "water" (420,000), "drops" (164,000), and the prefix forms of common words are left out; "tap", "unsafe", "storm", "bleach", "gallon", and "drinkable" stay.
- Part counts come from `SELECT COUNT(*) ... MATCH` and are cached for the life of the app (the bundled index never changes). For the pruning decision counting stops at the limit (`LIMIT limit + 1`), and a prefix form (`"ones"*`) is not counted when its word is already over the limit: FTS5 merges the doclist of every word with that prefix just to count it (0.7 s for `"ones"*`, since "ones" stems to "on"). Exact counts are taken only when every part is over the limit, to keep the two rarest. `word_frequencies` (answer source checks) uses the same cache for exact counts and the index's stored passage count.
- The builder now stores `meta.passage_count`, so `Library::open` does not count 11.6 million rows from the stick at start. Older indexes are counted as before.

## Why

FTS5 scores every passage that matches any part of an OR query before it can sort them. With 11.6 million passages a question with common words matched millions of rows: BM25 search took p50 6.1 s and p90 13.7 s on the retrieval benchmark (60 questions, `evals/retrieval/labels.json`, M3 Max under heavy load from other jobs; unloaded the same queries ran in about a third of that). Counting a part's passages costs about 1/25 of scoring them.

Retrieval benchmark on the Essentials + MedlinePlus + Full index, BM25 only, by share (same machine and load for every row):

| Share left out above | p50 | p90 | Tuning hit@5 | Tuning recall@5 | Tuning recall@10 | Tuning MRR | Paraphrase hit@5 | Paraphrase MRR |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| none (every part) | 6,139 ms | 13,690 ms | 0.714 | 0.298 | 0.414 | 0.562 | 0.333 | 0.201 |
| 5% | 1,026 ms | 3,354 ms | 0.743 | 0.319 | 0.436 | 0.570 | 0.333 | 0.226 |
| 2% | 473 ms | 1,601 ms | 0.714 | 0.311 | 0.427 | 0.545 | 0.292 | 0.215 |
| **1%** | **289 ms** | **1,335 ms** | **0.743** | **0.305** | **0.433** | **0.568** | **0.250** | **0.222** |
| 0.5% | 211 ms | 467 ms | 0.743 | 0.290 | 0.359 | 0.567 | 0.250 | 0.201 |

1% is about 20 times faster at p50 and scores at least as well as searching every part on the tuning set. The paraphrase set (24 questions) has one question fewer in the top 5 (0.333 to 0.250) and a better MRR. 0.5% starts to lose recall@10. For comparison, Essentials alone scores tuning hit@5 0.743, recall@5 0.390, paraphrase hit@5 0.375: the Full pack itself costs some keyword recall on emergency questions, with or without this change, because Wikipedia passages now compete for the top places.

Lowering the Full pack's weight to 0.8 (below WikiMed's 1.0) was tried on a copy of the index: tuning recall@5 0.324 and paraphrase hit@5 0.250 at 1%, no clear gain, so the weight stays 1.0.

With the capped counts and the prefix shortcut, the same benchmark at a load near 100 gives keyword p50 141 ms and p90 256 ms, hybrid p50 163 ms and p90 269 ms (Essentials alone: 106 and 189, hybrid 119 and 205); quality is the same as the 1% row. Full numbers and the space table are in `docs/library-sources.md`.

Alternatives that lost: matching the left-out words on titles only (`title : "battle"`, so "battle of gettysburg" ranks the article "Battle of Gettysburg" above 6th; a column filter reads the word's whole doclist, about 300 ms a word); rescoring a rare-word candidate set with the full expression through `rowid IN (...)` (FTS5 then recomputes each phrase's statistics per row; it did not finish in 10 minutes); a separate index per pack (the Full pack's own query would be just as slow); lowering the candidate count (FTS5 scores every match whatever the LIMIT).
