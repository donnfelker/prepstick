# Prep Stick

A private, offline AI chat and reference library on a USB stick. Plug it into a Windows, macOS or Linux computer, double-click the launcher for that OS, and a chat opens in the browser. An open-weight model runs on the computer's CPU or GPU, answers cite passages from the bundled library, and nothing is installed on the computer or sent over the internet. Chats stay on the stick.

**Website:** [https://prepstick-marketing.donnfelker.workers.dev/](https://prepstick-marketing.donnfelker.workers.dev/)
**Install it yourself:** [Download and install](https://prepstick-marketing.donnfelker.workers.dev/install)

![Prep Stick map](docs/maps-screenshot.png)

## What's on the stick

- **Chat** with Scout (Qwen3.5 4B) or Ranger (Qwen3.5 9B) through llama.cpp, picked to fit the computer. Answers cite the library passages they came from.
- **Library**: US government and Creative Commons material (CDC, FEMA, Ready.gov, EPA, USDA, US Army manuals, MedlinePlus, WikiMed), with optional packs for full Wikipedia and pre-1931 public domain books. Search is keyword plus vectors.
- **Maps**: a world overview with search for 237,105 towns, street-level region add-ons, and offline directions by car or on foot.
- **Voice input** (whisper.cpp), **notes**, **photo questions** (off until they pass the vision eval), an optional **passphrase lock**, and opt-in **phone access** on the local network.
- **Updates** from one downloaded, signed file, applied with a backup first, and a way to install onto a drive you own.
- **Read Without the App**: a plain folder of the key guides that opens in any browser.

Answers can be wrong and are not professional advice.

## Requirements

- **To run a stick:** a Windows 10 or 11 PC, a Mac on macOS 13.3 Ventura or newer (Apple Silicon or Intel), or a 64-bit Intel or AMD Linux computer (Ubuntu 22.04, Debian 12, Fedora 36 or newer). Chat needs 8 GB of RAM or more (16 GB for the larger model). With 4 to 7 GB you can still search the library and use the maps. Chrome, Edge, Firefox or Safari.
- **To build from source:** Rust 1.99.1 (pinned in `rust-toolchain.toml`) and Node 25.

## Make a stick on a drive you own

The steps for Windows, macOS and Linux are on the [install page](https://prepstick-marketing.donnfelker.workers.dev/install). You need an empty USB drive of at least 64 GB, formatted as exFAT, plus Prep Stick Maker and the Prep Stick update file. Both are free downloads. They are not published yet; until they are, build from source below, or use `scripts/make-stick.sh` to assemble a stick image and copy it onto the drive.

## Build and run

```sh
cd ui && npm install && npm run build && cd ..
cargo build --workspace
cargo run -p prepstick-launcher -- --stick-root dev-stick
```

`dev-stick/` is a local copy of the stick layout with real engine and model files. It is not in git; `scripts/make-stick.sh` builds a full stick image, which you copy onto an exFAT drive labeled `PREPSTICK`.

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
- `docs/manual-tests.md`: checks on real machines and phones.
- `docs/api.md`: the UI and server API.
- `docs/decisions/`: one record per decision.
- `docs/design-system.md`: the Field Kit design system.
- `docs/library-sources.md`, `docs/maps.md`, `docs/update-file-format.md`, `docs/release.md`.
- `docs/digital-edition.md`: how Prep Stick Maker writes a stick onto a drive you own.

## Contributing

Issues and pull requests are welcome.

- Read `AGENTS.md` before you change the code. UI work follows `docs/design-system.md`.
- A design or scope choice needs a decision record in `docs/decisions/`.
- Run the test and lint commands above, and do not skip hooks.
- User-facing strings and docs use plain words, with no em or en dashes mid-sentence.
- Do not add network calls or TLS crates. The app stays offline, with the one documented exception for opt-in phone access on the local network.

## License

The Prep Stick app, launchers and tools in this repository are licensed under the MIT License. Copyright (c) 2026 Donn Felker. See [LICENSE](LICENSE).

The bundled library, maps and models keep their own licenses, listed on each stick in `library/LICENSES.md`, `maps/ATTRIBUTION.md` and `licenses/`.
