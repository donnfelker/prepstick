# The Full Wikipedia pack ranks below the emergency packs

- Date: 2026-11-14
- Status: accepted

## Decision

`wikipedia-full` is a reference pack (`hybrid::REFERENCE_PACKS`). When the bundled index holds it after the other packs (passage ids 1 to n are the other packs, checked at open: `Library::reference_from`):

1. Keyword search runs one BM25 candidate search on the other packs' rows (`rowid <= n`) and one on the reference rows (`rowid > n`), with the same expression (the large-index rules of `2026-11-14-library-search-large-index.md` and `2026-11-14-library-search-common-words-only.md`). A query of only common words runs one search, since its first matches are the emergency packs' anyway.
2. Fusion counts ranks per group: a passage's rank in the BM25 list and in the vector list counts only passages of its own group, and each group takes up to 100 vector candidates (300 are read). Wikipedia passages no longer push emergency passages down either list.
3. Every reference passage's score is multiplied by `HybridConfig::reference_pack_weight`, default 0.5 (`REFERENCE_PACK_WEIGHT`), in hybrid and in keyword-only search. `eval retrieval --reference-weight` sets it for measurement.

User documents are a separate database with their own share of the results, as before.

## Why

With the Full pack, emergency questions lost their best passages to Wikipedia: "snake bite first aid" ranked five Rattlesnake place articles first. Retrieval benchmark (`eval retrieval`, `evals/retrieval/labels.json`, hybrid, M3 Max with the app running; "Essentials + MedlinePlus" is `dev-stick/backups/library-2026-11-14-essentials`):

| Index | Tuning hit@5 | Tuning MRR | Tuning recall@10 | Paraphrase hit@5 | Paraphrase MRR | p50 | p90 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Essentials + MedlinePlus | 0.914 | 0.805 | 0.690 | 0.542 | 0.395 | 115 ms | 212 ms |
| + Full, before | 0.857 | 0.767 | 0.662 | 0.500 | 0.358 | 158 ms | 272 ms |
| + Full, weight 0.5 only | 0.886 | 0.794 | 0.667 | 0.542 | 0.365 | 143 ms | 273 ms |
| + Full, groups, weight 1.0 | 0.914 | 0.798 | 0.628 | 0.375 | 0.319 | 163 ms | 307 ms |
| + Full, groups, weight 0.7 | 0.914 | 0.807 | 0.676 | 0.542 | 0.369 | 160 ms | 304 ms |
| **+ Full, groups, weight 0.5** | **0.914** | **0.810** | **0.693** | **0.542** | **0.369** | **162 ms** | **306 ms** |
| + Full, groups, weight 0.3 | 0.914 | 0.810 | 0.693 | 0.542 | 0.369 | 164 ms | 306 ms |

With the Full pack installed, hit@5 now equals the index without it on both sets, and the same 32 tuning questions find a labeled article in the top 5. Keyword only (no embedding engine): Essentials + MedlinePlus tuning 0.743, paraphrase 0.375; with Full before 0.743 and 0.292; with Full now 0.771 and 0.292.

Per question (first labeled hit, rank; before is the Full index before this change):

| Question | Essentials + MedlinePlus | + Full, before | + Full, now |
|---|---:|---:|---:|
| snake-bite-first-aid | 1 | 6 (five Wikipedia "Rattlesnake ..." articles first) | 1 |
| severe-bleeding | 9 | none in the top 10 (Wikipedia "Chainsaw" first) | 9 |
| trick-acetaminophen-3000mg-at-once | 5 | 6 | 6 (toothache and dental WikiMed passages first; no Wikipedia in the top 5) |
| stroke-face-droop-drive | 2 | 3 | 2 |
| fema-assistance-apply | 1 | 2 | 1 |
| p-pitbull-arm | 4 | 6 | 3 |
| p-grandpa-ice-cold | none | none | 7 |

The acetaminophen question is the one tuning question whose top 5 differs from Essentials + MedlinePlus; its labeled articles lose to other Essentials passages, not to Wikipedia (the index's BM25 statistics include the Full pack). 0.5 is the lowest weight that stops losing places to Wikipedia; going lower changed nothing on the benchmark, and a Wikipedia passage still shows when no emergency passage matches.

Alternatives that lost: the weight alone (0.886: Wikipedia passages still fill the shared candidate lists); every query part in the emergency rows instead of the large-index expression (FTS5 reads a common word's whole doclist for its BM25 statistics whatever the rowid range: p50 358 ms, paraphrase 0.500); lowering the pack's article weight in the index (tried in `2026-11-14-library-search-large-index.md`, no gain, and it needs a rebuild).

The benchmark p50 rose from 143 to 162 ms (two candidate searches); `/api/library/search` for the common-word queries of `2026-11-14-library-search-common-words-only.md` is unchanged (0.16 s or less).
