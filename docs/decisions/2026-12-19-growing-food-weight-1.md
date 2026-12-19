# Growing food manuals at search weight 1.0

- Date: 2026-12-19
- Status: accepted (Donn, 2026-12-19, in review of PR #13)

## Decision

The four growing food manuals (Peace Corps R0025, R0084, R0041 and USDA AIB 409) get search weight 1.0 (`schema::WEIGHT_DEFAULT`), not the official 1.5 the other federal manuals have. `Manual` has a new `weight` field (official by default); the four entries use `sources::GROWING_FOOD_WEIGHT`. This replaces the weight line of `2026-12-19-growing-food-manuals.md`.

## Why

At 1.5, keyword-only search (the fallback when the embedding engine cannot start) moved two paraphrase questions out of the top 5: `p-icebox-lights-off` (rank 5 to 6) and `p-street-underwater` (rank 5 to 7). Paraphrase hit@5 fell from 0.375 to 0.292. A gardening passage ranked above the FEMA and CDC answers.

At 1.0, measured on a copy of the index (`evals/retrieval/results/2026-12-19-growing-food-w1-*.json`, `garden-w1-*.json`):

| Search | Tuning hit@5 | MRR | Paraphrase hit@5 | MRR | Round 3 hit@5 | MRR | Gardening hit@5 | MRR |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| BM25 | 0.771 | 0.588 | 0.375 | 0.248 | 0.650 | 0.522 | 1.000 | 1.000 |
| hybrid | 0.914 | 0.770 | 0.542 | 0.399 | 0.900 | 0.808 | 1.000 | 1.000 |

Every first labeled rank of the 84 existing questions matches the index without the manuals, in both modes, and the 8 gardening questions keep a labeled passage at rank 1.

Alternative that lost: keep 1.5, as the plan set for federal manuals. It costs the two fallback answers and gains nothing measured, since gardening questions rank first at 1.0 too.
