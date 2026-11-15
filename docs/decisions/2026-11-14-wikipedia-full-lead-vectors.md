# Full Wikipedia pack: vectors for each article's lead passage only

- Date: 2026-11-14
- Status: accepted; the Essentials + MedlinePlus benchmark row is corrected by `2026-11-14-retrieval-baseline-correction.md`

## Decision

Hybrid search vectors for the Full Wikipedia pack cover one passage per article, its lead: `library-build embed --lead-only-pack wikipedia-full`. The lead is the first of an article's first 3 passages that is mostly prose (half its characters on lines of 100 or more characters that are not `Field | value` infobox rows), else passage 0. Wikipedia articles open with the infobox, so passage 0 is often only infobox rows. Every other Full passage (10,192,276 of 11,164,054) is found by keyword search only. Essentials and MedlinePlus keep a vector for every passage, as before.

`vectors.bin` holds 1,451,129 vectors (479,351 Essentials and MedlinePlus, reused from the earlier file; 971,778 Full leads), 568,843,032 bytes. Embedding the 971,778 leads took 5,464 s (1.5 h, 178 passages a second, Metal, machine shared with other jobs). The file format does not change: the app already searches whatever records the file holds, and fuses them with the BM25 list. `make-stick.sh` passes `--lead-only-pack wikipedia-full` whenever it embeds, and accepts a vector file with fewer records than passages when it was built for that index.

## Why

The plan's limits for full embedding were about 10 hours and about 4 GB. Full embedding of the pack misses both:

| | Passages | Vector file (392 bytes each, int8) | Embedding time at 137/s (measured, 20,000 WikiMed passages, machine shared) | at 200/s (Essentials rate, 2026-11-06) |
|---|---:|---:|---:|---:|
| Every Full passage | 11,164,054 | 4.38 GB (4.56 GB with Essentials) | 22.6 h | 15.5 h |
| **Lead passage per article** | **971,778** | **0.38 GB (0.57 GB with Essentials)** | **2.0 h** | **1.3 h** |

Size on the stick is only part of it. Vector search is a brute-force scan of the whole file for every query (`crates/library/src/vectors.rs`), so the file must sit in the page cache: on the 8 GB baseline laptop running the 4B model, a 4.5 GB file would be read from the stick (about 15 s at 300 MB/s) for most queries. 0.57 GB fits next to the model.

Retrieval benchmark (`evals/retrieval/labels.json`, 60 questions written for Essentials), hybrid search:

| Index | Tuning hit@5 | Tuning recall@10 | Tuning MRR | Paraphrase hit@5 | Paraphrase MRR | p50 | p90 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Essentials + MedlinePlus | 0.943 | 0.690 | 0.805 | 0.542 | 0.393 | 119 ms | 205 ms |
| Essentials + MedlinePlus + Full, lead vectors | 0.857 | 0.662 | 0.767 | 0.500 | 0.354 | 163 ms | 269 ms |
| same, keyword only | 0.743 | 0.433 | 0.568 | 0.250 | 0.222 | 141 ms | 256 ms |

Lead vectors bring hybrid search with the Full pack close to Essentials alone; the gap is Wikipedia passages taking places in the top 5 (the labels only name the articles judged when they were written, so some of those passages may answer too).

The lead is the part of a Wikipedia article that says what the subject is, which is what a question in other words most often needs to reach; keyword search still finds the details in the body. Alternatives that lost: the first 2 passages per article (1.9 million vectors, often an infobox plus the lead, 4 h); no vectors for the pack (the vector list then never brings a Wikipedia article whose words differ from the question); a smaller model (bge-small is already the smallest one tested, `2026-11-06-hybrid-search.md`).

## Follow-up

- If the baseline laptop scans 1.45 million vectors too slowly, try an approximate index (IVF) before shrinking the set further.
