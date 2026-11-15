# Retrieval benchmark: the Essentials + MedlinePlus baseline is 0.914, not 0.943

- Date: 2026-11-14
- Status: accepted (corrects the first benchmark row of `2026-11-14-wikipedia-full-lead-vectors.md`; that record's decision stands)

## Decision

The hybrid baseline for the Essentials + MedlinePlus index (`dev-stick/backups/library-2026-11-14-essentials`, its own `vectors.bin`, `evals/retrieval/labels.json`) is:

| Index | Tuning hit@5 | Tuning recall@10 | Tuning MRR | Paraphrase hit@5 | Paraphrase MRR |
|---|---:|---:|---:|---:|---:|
| Essentials + MedlinePlus | 0.914 | 0.690 | 0.805 | 0.542 | 0.395 |

`2026-11-14-wikipedia-full-lead-vectors.md` lists tuning hit@5 0.943 for this index. The verifier and this check (two runs, before and after the search changes of 2026-11-14, which do not touch an index without the Full pack) both get 0.914: 32 of 35 scored tuning questions, against 33. Recall@10 and MRR match the old row, so the difference is one question at rank 5 or 6; the old figure could not be reproduced from the files on the stick.

## Why

Later comparisons (`2026-11-14-reference-pack-weight.md`) measure the Full pack against this baseline, so it has to be a number anyone can reproduce: `eval retrieval --library dev-stick/backups/library-2026-11-14-essentials --vectors .../index/vectors.bin --embed-url <embedding engine>`.
