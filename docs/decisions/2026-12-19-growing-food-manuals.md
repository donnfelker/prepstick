# Growing food manuals in Essentials

- Date: 2026-12-19
- Status: accepted (plan `docs/plans/2026-12-19-growing-food-pack.md`); the weight is superseded by 2026-12-19-growing-food-weight-1.md and text only by 2026-12-19-growing-food-originals-shipped.md

## Decision

Four US federal manuals on growing food are added to the Essentials pack:

| Manual | Fetcher | Articles | Passages |
|---|---|---:|---:|
| Peace Corps R0025, Intensive Vegetable Gardening for Profit and Self-Sufficiency (2014) | `peace-corps` | 12 | 158 |
| Peace Corps R0084, Soil and Water Conservation for Small Farm Development in the Tropics (2014) | `peace-corps` | 10 | 301 |
| Peace Corps R0041, A Complete Handbook on Backyard and Commercial Rabbit Production (2014) | `peace-corps` | 8 | 103 |
| USDA AIB 409, Growing Your Own Vegetables (1977) | `usda-garden` | 19 | 404 |

- Public domain under 17 U.S.C. 105. URLs, credit lines and SHA-256 are in `docs/library-sources.md` and `sources::PEACE_CORPS` / `sources::USDA_GARDEN`. A downloaded file whose SHA-256 does not match is skipped with a message (`Manual::sha256`), the way `self-reliance-books.json` pins texts.
- Weight 1.5 (`OFFICIAL`), like the other federal manuals hosted off .gov.
- Each fetcher writes only its own files. `PackWriter` now leaves alone the files of a fetcher whose name starts with its own prefix (`usda-garden-*` when `usda` runs), so `fetch usda` does not delete the AIB 409 articles.
- R0025 and R0084 are written for tropical and semi-tropical climates. Their titles end in "(tropical climates)" and each has its own browse category, so the model sees the label in every citation. AIB 409 is the US guide (temperate) and R0041 needs no climate label.
- Text only for all four (`2026-12-19-growing-food-text-only.md`), with a pesticide rule (`2026-12-19-growing-food-pesticide-rule.md`), the Peace Corps `Ch N:` chapter split (`2026-12-19-pdf-short-chapter-headings.md`), and OCR repairs for AIB 409 (`2026-12-19-aib-409-ocr-repairs.md`).
- New labeled questions for these manuals: `evals/retrieval/gardening-labels.json` (8 questions).

Size: Essentials grows by 49 articles and 966 passages: index +2.1 MB (894.8 MB), vectors +0.38 MB (185.9 MB), markdown +1.1 MB. About 2.5 MB on a stick.

## Why

The library had canning (USDA Guide) and foraging (ATP 3-50.21) but nothing on growing vegetables, soil, compost or small livestock. Before this change 1 of the 8 gardening questions had a labeled passage in its top 5 (WikiMed Compost); after, all 8 do, at rank 1, in keyword and hybrid search:

| Gardening questions (8) | Search | hit@5 | MRR | recall@10 |
|---|---|---:|---:|---:|
| Before | BM25 and hybrid | 0.125 | 0.063 | 0.031 |
| After | BM25 | 1.000 | 1.000 | 0.969 |
| After | hybrid | 1.000 | 1.000 | 1.000 |

The existing 84 questions (`labels.json` and `round3-labels.json`, Essentials only, results in `evals/retrieval/results/2026-12-19-growing-food-*.json`):

| Search | Index | Tuning hit@5 | MRR | recall@10 | Paraphrase hit@5 | MRR | recall@10 | Round 3 hit@5 | MRR | recall@10 | p50 | p90 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| BM25 | before | 0.771 | 0.588 | 0.463 | 0.375 | 0.248 | 0.201 | 0.650 | 0.522 | 0.506 | 117 ms | 219 ms |
| BM25 | after | 0.771 | 0.588 | 0.453 | 0.292 | 0.240 | 0.190 | 0.650 | 0.508 | 0.493 | 113 ms | 211 ms |
| hybrid | before | 0.914 | 0.770 | 0.596 | 0.542 | 0.399 | 0.300 | 0.900 | 0.808 | 0.708 | 129 ms | 223 ms |
| hybrid | after | 0.914 | 0.770 | 0.596 | 0.542 | 0.399 | 0.300 | 0.900 | 0.808 | 0.708 | 123 ms | 222 ms |

Hybrid search, which the app uses whenever its embedding engine runs, keeps every question's first labeled rank. A manual passage enters the hybrid top 5 on one question (`trick-tomatoes-skip-lemon`, rank 5: AIB 409 on when to harvest tomatoes, no canning steps). None of the four manuals gives canning steps; they mention canning only in passing.

Keyword search alone (the fallback when the embedding engine cannot start) moves 7 first labeled ranks down by one or two, and two paraphrase questions leave the top 5: `p-icebox-lights-off` (rank 5 to 6, a Peace Corps passage about chicken manure) and `p-street-underwater` (rank 5 to 7, two R0084 passages about water on slopes). Water purification and bleach questions keep their ranks. See Follow-up.

Alternatives that lost:

- A separate optional pack: these are current federal guides on food, the same kind as the canning guide already in Essentials, and they add 2.5 MB.
- Shipping the originals: see the text-only record.

## Follow-up

- Keyword-only fallback: two paraphrase questions drop out of the top 5 at weight 1.5. Measured on a copy of the index with the four manuals at weight 1.0: in keyword and in hybrid search every first labeled rank of the 84 questions matches the index without the manuals, and the 8 gardening questions keep hit@5 1.000 and MRR 1.000 in both (`evals/retrieval/results/2026-12-19-growing-food-w1-*.json`, `garden-w1-*.json`). Proposed, not applied, because the plan sets the official weight; Donn decides in review.
