# Hybrid search (BM25 plus bge-small-en-v1.5 vectors), on by default

- Date: 2026-11-06
- Status: accepted

## Decision

Library search fuses the existing BM25 list with a vector list by reciprocal rank fusion, and this is on by default (`Settings::hybrid_search`, default `HYBRID_SEARCH_DEFAULT = true`).

- Embedding model: **bge-small-en-v1.5**, Q8_0 GGUF from `ggml-org/bge-small-en-v1.5-Q8_0-GGUF`, MIT, 36,685,152 bytes, SHA-256 `f046db1dc724cf4f6f0a0c5917e922823b73eb1d27b8f9a9c2797f7866974804`, 384 dimensions, CLS pooling. Query prefix `Represent this sentence for searching relevant passages: ` (from the model card), no document prefix. Passages are embedded as `title + "\n" + text`, cut to 512 tokens.
- Vectors: `library/index/vectors.bin`, int8 with one f32 scale per vector, one record per passage keyed by passage rowid, header with model id, SHA-256, dimensions, prefixes, and the index's `built_at` and passage count. A file for another index or another model is refused. Built by `library-build embed`.
- Fusion: `1/(k + rank_bm25) + w/(k + rank_vector)` per database, `k = 20`, `w = 1.5`, 100 vector candidates per database, brute-force cosine over the memory-mapped file (4 threads, integer dot products). Then the existing per-article cap and user-document share.
- Runtime: the launcher starts a second llama-server with `--embedding` on 127.0.0.1 (session API key in the environment, `--no-ui`, `--offline`, localhost CORS, 2 slots of 512 tokens, 2 threads, `--cache-ram 0`, `--device none`). The server watches its state; anything but `ready` with a matching model means BM25 only, logged, no error to the user. User documents are embedded in the background after upload (`passage_vectors` in `data/documents.sqlite`); deleting a document deletes its vectors.
- `make-stick.sh` ships the model (`models/manifest.json` → `embedding`), its MIT notice (`licenses/bge-small-en-v1.5-MIT.txt`), and `vectors.bin`; it rebuilds the vectors when they do not match the stick's index (for example after a pack is left out) and drops the embedding model when it cannot. SHA256SUMS covers both files.

## Why

Measured with `eval retrieval` (search only, the same `search_hits` path `search_library` uses, labels in `evals/retrieval/labels.json` and `round3-labels.json` written before any comparison). recall@k is the share of a query's labeled articles in the first k passages the tool would show; MRR is over the first 10.

| Set | Queries | Search | recall@5 | recall@10 | MRR@10 | hit@5 |
|---|---|---|---|---|---|---|
| Tuning (questions, heldout, round2) | 35 | BM25 | 0.396 | 0.516 | 0.630 | 0.743 |
| | | Hybrid | **0.540** | **0.685** | **0.805** | **0.914** |
| Paraphrase (stressed lay wording) | 24 | BM25 | 0.134 | 0.228 | 0.274 | 0.375 |
| | | Hybrid | **0.226** | **0.328** | **0.395** | **0.542** |
| Round 3 (held out, untuned) | 20 | BM25 | 0.485 | 0.512 | 0.627 | 0.750 |
| | | Hybrid | **0.632** | **0.692** | **0.803** | **0.900** |

Recall@5 is up 14.4 points on the tuning set and 14.7 on round 3, past the bar set for turning it on (5 points on tuning, not worse on round 3). Per query on tuning plus paraphrase, 33 got better and 10 got worse (mostly one labeled article fewer in the top 5; four paraphrases lost their only BM25 hit, for example "feels like an elephant is sitting on my chest"). The request's own example, "my kid ate something from under the sink", is still missed by both. Results: `evals/retrieval/results/2026-11-06-*.json`.

Model choice, on a 75,227-passage subset (every passage of a labeled article, the FTS5 top 300 for each query, 60,000 random passages; optimistic in absolute terms, fair between models), best setting `k = 20, w = 1.5`:

| Model | License | GGUF | Dims | Tuning r@5 / r@10 / MRR | Paraphrase r@5 / r@10 / MRR | Query embed (CPU, 2 threads) | Engine RSS |
|---|---|---|---|---|---|---|---|
| bge-small-en-v1.5 Q8_0 | MIT | 37 MB | 384 | **0.596** / 0.710 / **0.845** | 0.257 / 0.380 / 0.434 | 3.3 ms p50 | 157 MB |
| snowflake-arctic-embed-m-v1.5 Q8_0 | Apache-2.0 | 118 MB | 768 | 0.574 / **0.791** / 0.790 | **0.288** / **0.410** / **0.449** | 10.6 ms | 300 MB |
| nomic-embed-text-v1.5 Q8_0 (`search_query: ` / `search_document: `) | Apache-2.0 | 146 MB | 768 | 0.543 / 0.714 / 0.754 | 0.193 / 0.298 / 0.391 | 11.1 ms | 357 MB |

bge-small has the best recall@5 and MRR on the tuning set at a third of the size, half the vector storage, and a third of the query time. arctic-m is a little better on recall@10 and paraphrases but not by enough to pay double the RAM and storage on an 8 GB laptop. The fusion grid was k in {20, 60}, w in {0.5, 1, 1.5, 2}, candidates in {50, 100, 200}; more vector weight helped up to 1.5, candidates past 100 did not. Sweep: `evals/retrieval/results/2026-11-06-model-sweep-subset.json`.

int8 against f32 for bge-small on the subset: recall@5 0.596 both, recall@10 0.710 vs 0.714, MRR 0.845 vs 0.827. int8 costs nothing measurable, so it ships (188 MB instead of 736 MB).

Costs, measured on the M3 Max dev machine:

- Storage: `vectors.bin` 187,861,760 bytes for 479,238 passages, plus the 36.7 MB model.
- Build: 2,431 s (40.5 min) for the full index on Metal, at nice 19 with another agent's 9B eval sharing the GPU.
- RAM: embedding engine 157 to 164 MB RSS (CPU); the search process grows by 186 MB once the vector file is paged in (file-backed, so the OS can drop it under pressure). About 350 MB in all, which fits next to the 4B model on the 8 GB baseline.
- Latency: `search_hits(5)` p50 91 ms and p90 189 ms with BM25, 106 ms and 204 ms hybrid (about +15 ms). A query embedding is 3.3 ms p50, 7.7 ms p90 on two CPU threads. On the GPU it was 10.8 ms with the chat model's eval running, which is why the embedding engine is CPU only.

Alternatives that lost: an ANN index (HNSW) is not needed at 479k vectors (brute force is a few milliseconds) and adds a dependency and a build step; f16 storage doubles the file for no measured gain; storing vectors in SQLite instead of a flat file would make each search read through SQLite pages instead of one mapped scan.

## Follow-up

- `dev-stick/models/manifest.json` still has no `embedding` entry (another agent was running evals from dev-stick), so `cargo run -p prepstick-launcher -- --stick-root dev-stick` stays keyword-only until it is added. `dev-stick/library/index/vectors.bin` is in place.
- Run the chat safety eval with hybrid on before the next gate decision: better retrieval should help answers, but that is not measured here.
- `make-stick.sh` was checked for syntax and its vector check was run against dev-stick; a full image build (which re-embeds after dropping MedlinePlus, about 40 minutes) was not run.
- The query prefix in `make-stick.sh`'s rebuild is bge-specific; a model change must update it (it is stored in the vector header, which is what runtime uses).
