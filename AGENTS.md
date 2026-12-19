# Prep Stick

## What this is

Prep Stick is a USB stick holding a private, offline AI chat and reference library. The user plugs it into a Windows, macOS, or Linux computer, double-clicks the launcher for that OS, and a chat UI opens in the browser, backed by an open-weight model running on the host's CPU or GPU. Nothing is installed on the host, the app makes no outbound connections, and chats stay on the stick. Answers cite passages from a bundled library of public-domain and Creative Commons material (US government manuals, CDC, FEMA, MedlinePlus, WikiMed) or from files the user adds.

- UI ↔ server API contract: `docs/api.md`
- Decision records: `docs/decisions/`
- Design system (Field Kit): `docs/design-system.md`, mockups in `docs/design/field-kit/`. Every UI change follows it.

## Tech stack

| Layer | Choice |
|---|---|
| Launcher | Rust (`prepstick` binary): hardware detection (sysinfo), model and engine choice, process supervision (tokio) |
| Inference engine | llama.cpp `llama-server` sidecar, one build per OS and backend (Metal, Vulkan, CUDA, CPU-AVX2, CPU-baseline), OpenAI-compatible API on 127.0.0.1 |
| Models | Apache 2.0 GGUF, Q4_K_M: Qwen3.5 4B (Standard tier, shown as "Scout"), Qwen3.5 9B (Large tier, shown as "Ranger"). The UI shows the product names; the real names are on About and in Settings, "Model details" (`docs/decisions/2026-12-07-model-names-scout-ranger.md`, `docs/decisions/2026-12-18-model-details-in-settings.md`). Why not a newer Qwen: `docs/decisions/2026-11-15-stay-on-qwen35.md` |
| Vision projector | `mmproj-*.gguf` (F16, Apache 2.0) per chat model, loaded by `llama-server --mmproj`; chat photos are re-encoded JPEGs sent as `data:` URLs on loopback. Ships only when its entry in `evals/gate.json` → `vision` passes (none does yet) or with `make-stick.sh --allow-unvetted-vision` |
| Speech sidecar | whisper.cpp `whisper-server` with `ggml-base.en` (MIT), one build per OS, on 127.0.0.1, started on the first `POST /api/transcribe` and stopped after 5 idle minutes; the server decodes uploads with symphonia |
| Embedding sidecar | a second `llama-server --embedding` with bge-small-en-v1.5 Q8_0 (MIT) for hybrid search: BM25 plus int8 passage vectors (`library/index/<pack>.vectors.bin`, one file per pack), fused by reciprocal rank |
| Updates | update files read by the frozen `crates/update`; applied by `crates/apply` from `prepstick --apply` behind the launcher's Update screen; built by `tools/make-update` (`scripts/make-update.sh`) as a full file plus `PrepStick-addon-<id>-<version>` files; `release.json` (schema 1) in the body, `VERSION`, `SHA256SUMS` and `release.json` at the stick root |
| App server | Rust, axum, SSE streaming, reqwest (no TLS, loopback only) to the engines |
| Storage | SQLite via rusqlite (bundled, WAL) for chats and notes; `data/settings.json` for settings; optional passphrase lock (Argon2id key, XChaCha20-Poly1305 sealed fields, photos and pins) |
| Search | SQLite FTS5 with BM25 over ~1,500-character passages, one index file per pack (`library/index/<pack>.sqlite`, each searched on its own connection and merged; an older single `library.sqlite` is still read), plus vectors (above); the Full Wikipedia pack and the optional self-reliance pack (pre-1931 books, citations labeled historical) rank below the emergency packs; model tools `search_library`, `read_article`, `show_article`, `find_place`, `get_directions` |
| UI | Svelte 5 + Vite + TypeScript, built to `ui/dist`, embedded with rust-embed |
| Maps | PMTiles served with range requests, MapLibre GL JS; gazetteer in SQLite FTS5 (`crates/maps`, built by `tools/map-build` from OpenStreetMap); a world overview on every stick (`map-build world`: a pinned Protomaps planet build cut to z8, GeoNames cities500 place search) drawn under the regional packs; region add-ons (`map-build extract-region <id>`, catalog `tools/map-build/regions.json`: 15 world regions and 50 US states) cut from the same Protomaps build to z15 with a GeoNames allCountries gazetteer (safety places from OSM when an extract is given) and, for US states, a Geofabrik road graph, update component `map-<id>` |
| Routing | offline turn-by-turn directions: a road graph from OpenStreetMap with one contraction hierarchy per profile (car, foot) via `fast_paths`, in `maps/roads-<region>.bin`; no live traffic or closures, so every route carries the closed-roads notice |
| Phone access | an opt-in second listener on one private LAN address, plain HTTP, paired devices only, off at every launch (`docs/decisions/2026-11-14-phone-access-lan-exception.md`) |
| Stick | 64 GB USB 3.2, exFAT, single partition |
| Toolchain | Rust 1.99.1 pinned in `rust-toolchain.toml`, edition 2024; Node 25 + npm for the UI |
| CI | GitHub Actions on Windows, macOS, Linux; cargo-deny bans TLS crates |

## Layout

- `crates/common`: shared types (stick paths, manifest, tiers, engine state, settings, release.json (schema 1) and `SHA256SUMS` parsing). The contract every other crate builds on.
- `crates/launcher`: the `prepstick` binary. Runs the app server in-process and opens the browser.
- `crates/server`: axum app server (library crate).
- `crates/library`: FTS5 and hybrid search over the bundled library and user documents, model tools, citations.
- `crates/maps`: map packs, gazetteer, pins, road graph and routing, map chat tools.
- `crates/apply`: applies update files (`prepstick-apply`): check, plan and the four space cases, `data/` backup, staged extract, the `.update/journal.json` commit and resume. Journal format 1 (`Journal` in `crates/apply/src/journal.rs`) is frozen (Rules). Used by `--apply` and the Update screen in the launcher, and by `--install` and the Install screen (the digital edition, `docs/digital-edition.md`), which install a full update file onto an empty drive.
- `crates/update`: the frozen update file reader (`prepstick-update`): envelope format 1, keys, the scan for update files, the hand-off to the new launcher. Format: `docs/update-file-format.md`.
- `tools/library-build`: builds library packs, the prebuilt index, the vector file, and the `Read Without the App/` fallback folder (`library-build fallback`, `docs/fallback-folder.md`).
- `tools/map-build`: builds a map region (PMTiles, gazetteer, overlays, road graph) from OpenStreetMap and public data, the world overview (`map-build world`), and region add-ons (`map-build extract-region`, catalog `regions.json`).
- `tools/eval`: safety eval, vision eval, and the retrieval benchmark (`eval retrieval`).
- `tools/make-update`: builds update files from a stick image (`release.json`, the full file, add-ons), the stick's own `release.json`, and update keys. Keys: `docs/update-keys.md`; hosting: `docs/download-page.md`; release history: `packaging/update/history.json`.
- `ui/`: the SPA.
- `scripts/`, `packaging/`: spike benchmark, `make-stick`, `make-update`, per-OS launchers, licenses.
- `dev-stick/` (gitignored): a local copy of the USB layout with real engine and model files. `scripts/make-dev-stick.sh` makes one (`docs/dev-stick.md`).

## Commands

- Build: `cargo build --workspace`
- Test: `cargo test --workspace`
- Lint: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings`
- UI: `cd ui && npm install && npm run build`
- Run: `cargo run -p prepstick-launcher -- --stick-root dev-stick` (make `dev-stick/` first: `scripts/make-dev-stick.sh`)

## Decisions

Every decision goes in a dated decision record: one file per decision in `docs/decisions/`, named `YYYY-MM-DD-short-slug.md`, using the template in `docs/decisions/README.md`. This covers choices of library, format, naming, scope, deviations from the spec or plan, and gate waivers. Never edit an old record to change a decision: add a new one and mark the old one superseded.

## Rules

- Shared dependency versions live in the root `Cargo.toml` `[workspace.dependencies]`. Crate-only deps go in that crate's `Cargo.toml`.
- Nothing makes outbound network calls. Servers bind `127.0.0.1` only, with one exception: the opt-in phone access listener on one private LAN address, under the limits in `docs/decisions/2026-11-14-phone-access-lan-exception.md` (off at every launch, pairing required, allow list, plain HTTP). Engines and sidecars stay on loopback. No TLS crates (rustls, native-tls, openssl) in the dependency tree.
- Every `/api/*` response is `Cache-Control: no-store`; user data never goes into the host browser's cache.
- The update file reader (`crates/update`, format 1 in `docs/update-file-format.md`) is frozen: every launcher ever sold must read files built later. A change to the envelope needs a new format version, read alongside format 1, and a decision record. Never commit production keys; test keys have `test-` ids and live only in `crates/update/src/test_keys.rs`.
- The update journal format 1 (`.update/journal.json`, `Journal` in `crates/apply/src/journal.rs`, fields in `docs/update-file-format.md`, "The update journal") is frozen: every launcher ever sold reads it to finish a pulled stick's commit. Never rename, retype or drop a field. A change needs a higher `format` that keeps `format`, `body_sha256` and `update_file` with their meanings, plus a decision record (`docs/decisions/2026-11-16-journal-format-frozen.md`). The rest of `crates/apply` may change in any release.
- Keep writes to the stick small: SQLite WAL, debounced saves, atomic renames.
- User-facing strings and docs: no em or en dashes mid-sentence, plain words.
- UI work follows `docs/design-system.md` (Field Kit): its tokens, fonts, components and rules. Read it before touching `ui/`. A change to the design system needs a decision record.
- Models: stay on Qwen3.5 4B and 9B. Qwen3.8 has no official small models (only 27B and 2.4T); the "Qwen3.8 4B/9B" GGUFs are unvetted community distills. Don't switch models because a newer version exists: a new model must run the safety eval and the retrieval benchmark, and gets a decision record (`docs/decisions/2026-11-15-stay-on-qwen35.md`).
- Chat is always on. Every stick ships its chat models, and no change may turn chat off, gate a chat model on an eval result, or make a stick library only by choice. This rule is Donn's (2026-12-19, `docs/decisions/2026-12-19-chat-always-on.md`); only Donn changes it. The safety eval still runs and its results are reported in `docs/eval-results.md` and `evals/gate.json`, but they never take a chat model off. Library only stays the fallback for a computer without the memory for chat. The vision projector keeps its own gate.
- No medical, legal, or survival claims in UI copy. The disclaimer says answers can be wrong and are not professional advice.
