# Prep Stick

## What this is

Prep Stick is a USB stick holding a private, offline AI chat and reference library. The user plugs it into a Windows, macOS, or Linux computer, double-clicks the launcher for that OS, and a chat UI opens in the browser, backed by an open-weight model running on the host's CPU or GPU. Nothing is installed on the host, the app makes no outbound connections, and chats stay on the stick. Answers cite passages from a bundled library of public-domain and Creative Commons material (US government manuals, CDC, FEMA, MedlinePlus, WikiMed) or from files the user adds.

- Spec: https://claude.ai/artifact/PuJGX69TDi27FsZni6pGdQ
- Plan and checklist: `docs/plans/2026-11-05-prep-stick-v1.md` (tick items as they land)
- UI ↔ server API contract: `docs/api.md`
- Decision records: `docs/decisions/`

## Tech stack

| Layer | Choice |
|---|---|
| Launcher | Rust (`prepstick` binary): hardware detection (sysinfo), model and engine choice, process supervision (tokio) |
| Inference engine | llama.cpp `llama-server` sidecar, one build per OS and backend (Metal, Vulkan, CUDA, CPU-AVX2, CPU-baseline), OpenAI-compatible API on 127.0.0.1 |
| Models | Apache 2.0 GGUF, Q4_K_M: Qwen3.5 4B (Standard tier), Qwen3.5 9B or Gemma 4 12B (Large tier) |
| App server | Rust, axum, SSE streaming, reqwest (no TLS, loopback only) to the engine |
| Storage | SQLite via rusqlite (bundled, WAL) for chats; `data/settings.json` for settings |
| Search | SQLite FTS5 with BM25 over ~1,500-character passages; model tools `search_library`, `read_article`, `show_article` |
| UI | Svelte 5 + Vite + TypeScript, built to `ui/dist`, embedded with rust-embed |
| Maps (Phase 3) | PMTiles served with range requests, MapLibre GL JS |
| Stick | 64 GB USB 3.2, exFAT, single partition |
| Toolchain | Rust 1.99.1 pinned in `rust-toolchain.toml`, edition 2024; Node 25 + npm for the UI |
| CI | GitHub Actions on Windows, macOS, Linux; cargo-deny bans TLS crates |

## Layout

- `crates/common`: shared types (stick paths, manifest, tiers, engine state, settings). The contract every other crate builds on.
- `crates/launcher`: the `prepstick` binary. Runs the app server in-process and opens the browser.
- `crates/server`: axum app server (library crate).
- `crates/library`: FTS5 search over the bundled library and user documents, model tools, citations.
- `tools/library-build`: builds library packs and the prebuilt index.
- `ui/`: the SPA.
- `scripts/`, `packaging/`: spike benchmark, `make-stick`, per-OS launchers, licenses.
- `dev-stick/` (gitignored): a local copy of the USB layout with real engine and model files.

## Commands

- Build: `cargo build --workspace`
- Test: `cargo test --workspace`
- Lint: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings`
- UI: `cd ui && npm install && npm run build`
- Run: `cargo run -p prepstick-launcher -- --stick-root dev-stick`

## Decisions

Every decision goes in a dated decision record: one file per decision in `docs/decisions/`, named `YYYY-MM-DD-short-slug.md`, using the template in `docs/decisions/README.md`. This covers choices of library, format, naming, scope, deviations from the spec or plan, and gate waivers. Never edit an old record to change a decision: add a new one and mark the old one superseded.

## Rules

- Shared dependency versions live in the root `Cargo.toml` `[workspace.dependencies]`. Crate-only deps go in that crate's `Cargo.toml`.
- Nothing makes outbound network calls. Servers bind `127.0.0.1` only. No TLS crates (rustls, native-tls, openssl) in the dependency tree.
- Keep writes to the stick small: SQLite WAL, debounced saves, atomic renames.
- User-facing strings and docs: no em or en dashes mid-sentence, plain words.
- No medical, legal, or survival claims in UI copy. The disclaimer says answers can be wrong and are not professional advice.
