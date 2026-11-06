# Prep Stick

Offline AI chat and reference library on a USB stick. Spec: https://claude.ai/artifact/PuJGX69TDi27FsZni6pGdQ. Plan and checklist: `docs/plans/2026-11-05-prep-stick-v1.md`. UI ↔ server contract: `docs/api.md`.

## Layout

- `crates/common`: shared types (stick paths, manifest, tiers, engine state, settings). Contract for every other crate.
- `crates/launcher`: the `prepstick` binary. Detects hardware, picks engine build and model, supervises llama-server, runs the app server in-process, opens the browser.
- `crates/server`: axum app server (library crate). Embeds `ui/dist`.
- `crates/library`: FTS5 search over the bundled library and user documents, model tools, citations.
- `tools/library-build`: builds library packs and the prebuilt index.
- `ui/`: Svelte + Vite SPA, built to `ui/dist`.
- `scripts/`: dev and packaging scripts (`make-stick`, spike benchmark, per-OS launchers).
- `dev-stick/` (gitignored): a local copy of the USB layout with real engine and model files. Run against it with `PREPSTICK_ROOT=dev-stick`.

## Commands

- Build: `cargo build --workspace`
- Test: `cargo test --workspace`
- Lint: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings`
- UI: `cd ui && npm install && npm run build`
- Run: `cargo run -p prepstick-launcher -- --stick-root dev-stick`

## Rules

- Toolchain is pinned in `rust-toolchain.toml` (1.99.1, edition 2024).
- Shared dependency versions live in the root `Cargo.toml` `[workspace.dependencies]`. Crate-only deps go in that crate's `Cargo.toml`.
- Nothing makes outbound network calls. Servers bind `127.0.0.1` only. No TLS crates (rustls, native-tls, openssl) in the dependency tree.
- Keep writes to the stick small: SQLite WAL, debounced saves, atomic renames.
- Every user-facing string follows the writing rules: no em or en dashes mid-sentence, plain words.
- No medical, legal, or survival claims in UI copy. The disclaimer says answers can be wrong and are not professional advice.
