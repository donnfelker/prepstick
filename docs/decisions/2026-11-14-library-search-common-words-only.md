# Large index: a query of only common words takes the first matches, not the best

- Date: 2026-11-14
- Status: accepted (supersedes the "two rarest parts kept" rule of `2026-11-14-library-search-large-index.md`; the 1% share stays)

## Decision

In a bundled index of at least 2,000,000 passages (the Full Wikipedia pack installed):

- The BM25 candidate search uses only the MATCH parts found in at most 1% of passages (`COMMON_PART_SHARE`), even when that leaves one part. The old rule kept the 2 rarest parts, which needed exact counts of common words and then ranked a doclist of hundreds of thousands of passages. The short-query shortcut (two parts or fewer searched as typed) is gone too: every part is counted, with the count capped at the limit and cached.
- When every part is over 1% ("the", "is it", "what is the best way"), the candidates are the first 100 or more matches of the longest word in index order (`Candidates::First`: no `ORDER BY bm25`), then ranked as usual (BM25 of those rows, source weight, coverage of every query word, and the vector list in hybrid search). Packs are built in order, so Essentials and MedlinePlus passages come first.
- An index below 2,000,000 passages (Essentials with MedlinePlus) is searched as before.

## Why

The verifier measured `q=the` at 4 s with the Full pack. `/api/library/search?limit=20` through the app (hybrid on, M3 Max, 3 tries, the last two warm):

| Query | Before | After |
|---|---:|---:|
| the | 3.76 s | 0.16 s |
| the of and | 4.64 s | 0.14 s |
| a | 2.84 s | 0.13 s |
| is it | 2.59 s | 0.08 s |
| use | 0.78 s | 0.05 s |
| how do i use it | 0.77 s | 0.04 s |
| first aid | 0.87 s | 0.05 s |
| one two three four five | 0.30 s | 0.03 s |
| the people of the world | 0.49 s | 0.03 s |
| how do i purify water | 0.03 s | 0.03 s |

Retrieval benchmark (`eval retrieval`, hybrid, `evals/retrieval/labels.json`) on the Essentials + MedlinePlus + Full index is unchanged: tuning hit@5 0.857, MRR 0.767; paraphrase hit@5 0.500, MRR 0.358 (the old record: 0.857, 0.767, 0.500, 0.354). Benchmark latency p50 158 ms, p90 272 ms.

A query of only common words has no word that says what the user wants, so "the best 20 passages for 'the'" is not a better answer than the first 20; the cost was seconds of CPU on the 8 GB baseline. Alternatives that lost: refusing the query with "add more specific words" (the chat model sometimes searches short phrases, and an empty result would read as "the library has nothing"); searching every part unordered (an OR of several huge doclists took 0.43 s for "the of and"); exact counts to find the rarest common word (counting "the" reads its whole doclist).
