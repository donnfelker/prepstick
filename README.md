<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/hero-dark.png">
  <img alt="Prep Stick. The internet goes down. Your answers don't. Private, offline AI chat and a reference library on a USB stick. Local, no internet. Windows, Mac and Linux. Free download." src="docs/assets/readme/hero-light.png">
</picture>

<p align="center">
  <a href="https://prepstick-marketing.donnfelker.workers.dev/"><b>Website</b></a> ·
  <a href="docs/digital-edition.md"><b>Make a stick</b></a> ·
  <a href="#build-and-run"><b>Build from source</b></a> ·
  <a href="#docs"><b>Docs</b></a> ·
  <a href="LICENSE"><b>MIT license</b></a>
</p>

Prep Stick is a private, offline AI chat and reference library on a USB stick. Plug it into a Windows, macOS or Linux computer, double-click the launcher for that OS, and a chat opens in the browser. An open-weight model runs on the computer's CPU or GPU, answers cite passages from the bundled library, and nothing is installed on the computer or sent over the internet. Chats stay on the stick.

The app is open source under the MIT license, and the download is free.

## What's on the stick

- **Chat** with Scout or Ranger, two open-weight models run by llama.cpp, picked to fit the computer. Scout is Qwen3.5 4B and Ranger is Qwen3.5 9B; the app shows the real model behind each name in Settings, under Model details. Answers cite the library passages they came from.
- **Library**: US government and Creative Commons material (CDC, FEMA, Ready.gov, EPA, USDA, US Army manuals, MedlinePlus, WikiMed), with optional packs for full Wikipedia and pre-1931 public domain books. Search is keyword plus vectors.
- **Maps**: a world overview with search for 237,105 towns, street-level region add-ons, and offline directions by car or on foot.
- **Voice input** (whisper.cpp), **notes**, **photo questions** (off until they pass the vision eval), an optional **passphrase lock**, and opt-in **phone access** on the local network.
- **Updates** from one downloaded, signed file, applied with a backup first, and a way to install onto a drive you own.
- **Read Without the App**: a plain folder of the key guides that opens in any browser.

<table>
  <tr>
    <td valign="top"><img src="docs/assets/readme/screen-chat.webp" width="360" alt="Prep Stick chat: the end of an answer about an emergency kit, with its FEMA source and a Checked against the library label"><br><sub><b>CHAT</b> · cited from FEMA, checked against the library</sub></td>
    <td valign="top"><img src="docs/assets/readme/screen-reader.webp" width="360" alt="The library reader showing the Ready.gov article on water, with its source, license and credit"><br><sub><b>LIBRARY</b> · every article shows its source and license</sub></td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/assets/readme/screen-map.webp" width="360" alt="The offline map of Toronto from the North America map pack, at night"><br><sub><b>MAPS</b> · North America street map, offline</sub></td>
    <td valign="top"><img src="docs/assets/readme/screen-fallback.webp" width="360" alt="The Read Without the App folder: Prep Stick library pages with a grid of quick topics"><br><sub><b>READ WITHOUT THE APP</b> · opens in any browser</sub></td>
  </tr>
</table>

<sub>Real screens from test sticks. Map data © OpenStreetMap contributors, Protomaps, GeoNames (CC BY 4.0), Natural Earth, ESA WorldCover 2020 (CC BY 4.0).</sub>

Answers can be wrong and are not professional advice.

## How it runs

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/how-it-runs-dark.png">
  <img alt="How it runs. The stick holds the launchers, the llama.cpp and whisper.cpp engines, the models, the library, the maps and your data. On the computer, the prepstick launcher checks the CPU, GPU and memory and picks a model and engine; the app server and the chat, search and voice engines listen on 127.0.0.1 only; the browser shows Chat, Library, Notes and Map. Nothing is installed and nothing goes over the internet." src="docs/assets/readme/how-it-runs-light.png">
</picture>

## Requirements

- **To run a stick:** a Windows 10 or 11 PC, a Mac on macOS 13.3 Ventura or newer (Apple Silicon or Intel), or a 64-bit Intel or AMD Linux computer (Ubuntu 22.04, Debian 12, Fedora 36 or newer). Chat needs 8 GB of RAM or more (16 GB for the larger model). With 4 to 7 GB you can still search the library and use the maps. Chrome, Edge, Firefox or Safari.
- **To build from source:** Rust 1.99.1 (pinned in `rust-toolchain.toml`) and Node 25.

## Make a stick on a drive you own

The steps for Windows, macOS and Linux are in [docs/digital-edition.md](docs/digital-edition.md). You need an empty USB drive of at least 64 GB, formatted as exFAT, plus Prep Stick Maker and the Prep Stick update file. Both are free downloads. They are not published yet; until they are, build from source below, or use `scripts/make-stick.sh` to assemble a stick image and copy it onto the drive.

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

- [AGENTS.md](AGENTS.md): the stack, rules and commands in one place.
- [docs/manual-tests.md](docs/manual-tests.md): checks on real machines and phones.
- [docs/api.md](docs/api.md): the UI and server API.
- [docs/decisions/](docs/decisions/): one record per decision.
- [docs/design-system.md](docs/design-system.md): the Field Kit design system.
- [docs/library-sources.md](docs/library-sources.md), [docs/maps.md](docs/maps.md), [docs/update-file-format.md](docs/update-file-format.md), [docs/release.md](docs/release.md).
- [docs/digital-edition.md](docs/digital-edition.md): how Prep Stick Maker writes a stick onto a drive you own.

## Contributing

Issues and pull requests are welcome.

- Read [AGENTS.md](AGENTS.md) before you change the code. UI work follows [docs/design-system.md](docs/design-system.md).
- A design or scope choice needs a decision record in [docs/decisions/](docs/decisions/).
- Run the test and lint commands above, and do not skip hooks.
- User-facing strings and docs use plain words, with no em or en dashes mid-sentence.
- Do not add network calls or TLS crates. The app stays offline, with the one documented exception for opt-in phone access on the local network.

## License

The Prep Stick app, launchers and tools in this repository are licensed under the MIT License. Copyright (c) 2026 Donn Felker. See [LICENSE](LICENSE).

The bundled library, maps and models keep their own licenses, listed on each stick in `library/LICENSES.md`, `maps/ATTRIBUTION.md` and `licenses/`.
