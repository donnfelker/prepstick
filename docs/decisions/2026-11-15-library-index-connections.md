# Per-pack index files: one connection per file, hits merged in Rust

- Date: 2026-11-15
- Status: accepted (replaces the "opened together with SQLite ATTACH" detail of `2026-11-15-library-index-per-pack.md`; the split itself stands)

## Decision

The library opens each `library/index/<pack>.sqlite` on its own read-only connection instead of attaching them to one, and merges the hits in Rust (`crates/library/src/bundled.rs`, `Library::bundled_bm25`).

- **Files.** One complete index per pack (current schema, one `packs` row, passage ids from 1) and its vectors in `<pack>.vectors.bin`, whose header carries that file's `built_at` and passage count. The folder's per-pack files are used when there are any; otherwise its `library.sqlite` and `vectors.bin` (older sticks and images, read-only). A file whose pack another file already holds is left out and logged.
- **Identity.** A passage is (file, passage id) everywhere ids are used: BM25 hits, vector candidates, fusion, and the lookup of vector-only hits. Articles are found by id in the file that has them (ids are unique across packs; `library-build build` refuses an id that another pack's file in the output folder already has).
- **Search.** Every file is searched on its own thread with its own BM25 statistics and its own large-index rules (common-word pruning above 2,000,000 passages counts that file's passages, so Essentials is never pruned and Full Wikipedia is). A reference file whose query parts are all common (`Candidates::First`) is skipped when emergency packs are present. Vector candidates: each file's best 300, merged by cosine, best 300 kept, which is the list one vector file gave.
- **Merging.** The files' BM25 hits are one list scaled by the best hit of all files, as before. With two or more emergency pack files (Essentials and MedlinePlus), each file's BM25 is first multiplied by the shared IDF of the query parts it has over its own IDF of them (`idf_scales`, `HybridConfig::bm25_idf_scale`, on by default), since they shared one index before. The reference pack keeps its own group and its 0.5 weight (`2026-11-14-reference-pack-weight.md`).
- **Tools.** `library-build build` writes one file per pack; `library-build embed --index <pack>.sqlite` writes `<pack>.vectors.bin`; `library-build split` copies an older single index into per-pack files (rows copied, FTS5 rebuilt, vectors copied under the new ids; 10.5 minutes for the 22.87 GB dev index); `library-build licenses` writes `LICENSES.md` for some packs. `make-stick.sh` copies the kept packs' files and rewrites `LICENSES.md` for them; it rebuilds only from an older single index.

## Why

ATTACH gains nothing: FTS5 statistics are per table either way, so each file is a separate `MATCH` with its own BM25, and one connection would run them one after another. Separate connections search in parallel, have no 10-database limit, and a pack is added by dropping a file in the folder.

Retrieval benchmark (`eval retrieval`, `evals/retrieval/labels.json` and `round3-labels.json`, bge-small embedding engine on the CPU, M3 Max with other jobs running; results in `evals/retrieval/results/2026-11-15-*.json`). Before is the single index of the same packs with the code before this change; after is the per-pack files split from it.

| Index | Search | | Tuning hit@5 | recall@5 | recall@10 | MRR | Paraphrase hit@5 | MRR | Round 3 hit@5 | MRR |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Essentials only | hybrid | before | 0.886 | 0.466 | 0.596 | 0.769 | 0.542 | 0.393 | 0.900 | 0.807 |
| | | after | 0.886 | 0.466 | 0.596 | 0.769 | 0.542 | 0.393 | 0.900 | 0.807 |
| | BM25 | before | 0.771 | 0.381 | 0.463 | 0.588 | 0.375 | 0.248 | 0.650 | 0.522 |
| | | after | 0.771 | 0.381 | 0.463 | 0.588 | 0.375 | 0.248 | 0.650 | 0.522 |
| Essentials + Full | hybrid | after | 0.886 | 0.466 | 0.596 | 0.769 | 0.542 | 0.393 | 0.900 | 0.807 |
| Essentials + MedlinePlus | hybrid | before | 0.914 | 0.521 | 0.690 | 0.805 | 0.542 | 0.395 | 0.900 | 0.803 |
| | | after | **0.943** | **0.527** | 0.690 | 0.783 | 0.542 | **0.399** | 0.900 | 0.803 |
| | BM25 | before | 0.743 | 0.390 | 0.510 | 0.615 | 0.375 | 0.273 | 0.750 | 0.593 |
| | | after | 0.743 | 0.377 | 0.515 | 0.611 | 0.375 | **0.312** | 0.750 | 0.593 |
| All three (dev stick) | hybrid | before | 0.914 | 0.536 | 0.693 | 0.810 | 0.542 | 0.369 | 0.900 | 0.740 |
| | | after | **0.943** | 0.527 | 0.690 | 0.783 | 0.542 | **0.399** | 0.900 | **0.803** |
| | BM25 | before | 0.771 | 0.403 | 0.570 | 0.665 | 0.292 | 0.259 | 0.650 | 0.521 |
| | | after | 0.743 | 0.378 | 0.510 | 0.613 | **0.375** | **0.312** | **0.750** | **0.593** |

- Essentials only, the default image: every one of the 84 queries has the same top 10 as before, keyword and hybrid. One pack in one file has the same statistics as before.
- Essentials + Full now ranks exactly as Essentials alone on every set: Wikipedia passages no longer change the emergency packs' statistics or candidate lists.
- With MedlinePlus, hybrid hit@5 rises on the tuning set (33 of 35 against 32) and paraphrase and round 3 MRR rise, but tuning MRR falls by 0.022 to 0.027: three questions move their first labeled passage down (adult-choking 1 to 2, toddler-dehydration-vomiting 1 or 2 to 4, ibuprofen-adult-dose 4 or 5 to 6). These are orderings inside Essentials and inside MedlinePlus, each now on its own statistics; a factor per file cannot change them. Over all 79 scored questions hybrid MRR is 0.658 before and 0.671 after, hit@5 0.797 and 0.810.
- The all-three keyword rows also differ because the old single index pruned common words in the emergency rows too (its 11.6 million passages were over the limit). Each pack is now pruned by its own passage count, so the emergency packs are searched as without Full: tuning falls back to the Essentials + MedlinePlus level, paraphrase and round 3 rise.
- General-knowledge questions that only Full Wikipedia answers (14 questions, `evals/retrieval/reference-labels.json`, all three packs): keyword hit@5 0.143 before and after (MRR 0.117 and 0.096), hybrid hit@5 0 before and after. The Wikipedia article rarely reaches the top 5 either way, because of the 0.5 weight and the separate groups of `2026-11-14-reference-pack-weight.md`, not because of this change. In keyword-only search a weak emergency match now ranks a little higher against Wikipedia (each file's BM25 is on its own statistics, and Essentials scores rare words higher than the 11 million passage index did).
- Speed (same load for every row): hybrid p50 178 ms, p90 283 ms with all three packs (before 173 and 316); Essentials only 109 and 203 (before 116 and 210).

Alternatives that lost:

- Scaling each file's BM25 by its own best hit, as the documents index is: Essentials + MedlinePlus tuning hit@5 0.686 keyword only (0.743 before). `2026-11-15-after-*-perfile-*.json`.
- No IDF factor: hybrid tuning recall@5 0.510 instead of 0.527, the rest the same. `2026-11-15-after-*-noscale-*.json`.
- Exact BM25 on shared statistics: FTS5 does not give each part's share of a row's score, and asking for it per part on the candidate ids (`MATCH part AND rowid IN (...)`) took 100 ms for one prefix part on Essentials.

## Follow-up

- Donn: the tuning-set MRR drop above applies only to sticks with MedlinePlus (left out by default, pending legal review). Accept it for the gains on the other sets, or ask for another merge to try.
- `dev-stick/library/index/` holds the per-pack files beside the old `library.sqlite` and `vectors.bin`; the app uses the per-pack files. The old pair can be deleted.
