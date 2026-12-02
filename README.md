# Prep Stick

A private, offline AI chat and reference library on a USB stick. Plug it into a Windows, macOS or Linux computer, double-click the launcher for that OS, and a chat opens in the browser. An open-weight model runs on the computer's CPU or GPU, answers cite passages from the bundled library, and nothing is installed on the computer or sent over the internet. Chats stay on the stick.

![Prep Stick map](docs/maps-screenshot.png)

## What's on the stick

- **Chat** with Qwen3.5 4B or 9B through llama.cpp, picked to fit the computer. Answers cite the library passages they came from.
- **Library**: US government and Creative Commons material (CDC, FEMA, Ready.gov, EPA, USDA, US Army manuals, MedlinePlus, WikiMed), with optional packs for full Wikipedia and pre-1931 public domain books. Search is keyword plus vectors.
- **Maps**: a world overview with search for 237,105 towns, street-level region add-ons, and offline directions by car or on foot.
- **Voice input** (whisper.cpp), **notes**, **photo questions** (off until they pass the vision eval), an optional **passphrase lock**, and opt-in **phone access** on the local network.
- **Updates** from one downloaded, signed file, applied with a backup first, and a **digital edition** that installs onto a drive you own.
- **Read Without the App**: a plain folder of the key guides that opens in any browser.

Answers can be wrong and are not professional advice.

## Build and run

Needs Rust 1.99.1 (pinned in `rust-toolchain.toml`) and Node 25.

```sh
cd ui && npm install && npm run build && cd ..
cargo build --workspace
cargo run -p prepstick-launcher -- --stick-root dev-stick
```

`dev-stick/` is a local copy of the stick layout with real engine and model files. It is not in git; `scripts/make-stick.sh` builds a full stick image.

Test and lint:

```sh
cargo test --workspace
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings
cd ui && npm test && npm run check
```

## Layout

| Path | What it is |
|---|---|
| `crates/launcher` | the `prepstick` binary: hardware detection, engine choice, process supervision |
| `crates/server` | the axum app server |
| `crates/library` | search, citations and model tools |
| `crates/maps` | map packs, place search, road graph and routing |
| `crates/update`, `crates/apply` | reading and applying update files |
| `crates/common` | shared types |
| `ui/` | the Svelte 5 app |
| `tools/` | library, map, eval and update file builders |
| `scripts/`, `packaging/` | stick and release builds, per-OS launchers, licenses |

## Docs

- `AGENTS.md`: the stack, rules and commands in one place.
- `docs/plans/2026-11-05-prep-stick-v1.md`: the v1 plan and checklist.
- `docs/api.md`: the UI and server API.
- `docs/decisions/`: one record per decision.
- `docs/design-system.md`: the Field Kit design system.
- `docs/library-sources.md`, `docs/maps.md`, `docs/update-file-format.md`, `docs/release.md`.

## License

Proprietary. The bundled library, maps and models keep their own licenses, listed on each stick in `library/LICENSES.md`, `maps/ATTRIBUTION.md` and `licenses/`.
