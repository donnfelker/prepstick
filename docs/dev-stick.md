# Make your own dev-stick/

`dev-stick/` is a folder laid out like a real Prep Stick: `library/`, `models/`, `bin/<platform>/engine-*/`, `maps/` and `data/`. The launcher runs from it with `--stick-root dev-stick`, so you can work on the app without a USB drive.

It is not in git, and it should not be. A full one holds the chat models (2.7 GB and 5.7 GB), the llama.cpp engines, the Essentials library (about 1.3 GB, built from public sources and a 1 GB WikiMed download), and map files. Each part has its own license, and some packs are still waiting on a license review. `.gitignore` leaves out `dev-stick/`, `*.gguf`, `*.zim` and `*.pmtiles`.

## Quick start

You need Rust (rustup; `rust-toolchain.toml` pins the version), Node 25 with npm, Python 3, and curl and tar. On Linux the engine also needs `libgomp.so.1` (the `libgomp1` package).

```sh
scripts/make-dev-stick.sh                  # library only, no download
(cd ui && npm install && npm run build)    # the launcher embeds ui/dist, so build it first
cargo run -p prepstick-launcher -- --stick-root dev-stick
```

The browser opens on the app. With no model the chat is off and the library works: search, browse and read the 6 pages of the seed pack (`fixtures/library/seed`).

## Add more

Run the script again with what you want. It only adds: it keeps the library, models, engine and `data/` (your chats and settings) already there.

| Option | Adds | Download |
|---|---|---|
| `--model scout` | Qwen3.5 4B (the Standard tier) and the engine for this computer | 2.7 GB, plus about 25 to 45 MB of engine |
| `--model ranger` | Qwen3.5 9B (the Large tier) | 5.7 GB |
| `--hybrid` | the embedding model and library vectors, for hybrid search | 37 MB |
| `--pack DIR` | a library built from these pack folders, in place of the one there | none |
| `--out DIR` | a stick somewhere other than `dev-stick/` | |

For example, `scripts/make-dev-stick.sh --model scout --hybrid` gives you chat with the smaller model and hybrid search. Models come from Hugging Face and the engine from the llama.cpp releases on GitHub; each file is checked against the SHA-256 in `packaging/models/manifest.json` or `scripts/engine-assets.sha256`. The app itself never downloads anything.

The script leaves out vision projectors (photo input has not passed its safety eval) and the speech model. The chat models on a dev stick are not gated: `scripts/make-stick.sh` leaves every chat model off a real stick until it passes the safety eval (`evals/gate.json`), but a dev stick runs whatever you add.

### Which engine

| Computer | Engine folder | Notes |
|---|---|---|
| Mac with Apple silicon | `bin/macos/engine-metal/` | Metal; fast enough for both models |
| Intel Mac | `bin/macos/engine-metal/` | the CPU build; slow |
| Linux x86_64 | `bin/linux-x64/engine-cpu/` | CPU. For a Vulkan GPU also run `scripts/fetch-engine.sh --out dev-stick linux-vulkan` |
| Windows | | not in this script. `scripts/fetch-engine.sh windows-cpu` and `scripts/fetch-vcruntime.sh` lay out `bin/windows-x64/`; this has not been tried from Git Bash. WSL works as Linux |
| Linux on ARM | | no engine build; library only |

On a CPU, chat is slow. On a 16-core cloud server with shared cores, Scout read prompts at about 10 tokens a second and wrote less than 1 token a second, so one answer took more than 10 minutes. A Mac with Apple silicon or a GPU is the comfortable way to work on chat; a CPU-only machine is fine for library, maps and UI work.

## The real library

The seed pack is enough for most UI and server work. For the Essentials pack (what ships on a stick), follow "Build" in `docs/library-sources.md`: it fetches each public source and the WikiMed file into `tools/library-build/out/packs/essentials`. Then:

```sh
scripts/make-dev-stick.sh --pack tools/library-build/out/packs/essentials --hybrid
```

`--pack` replaces `dev-stick/library/`. Embedding the whole pack for hybrid search takes about 40 minutes on a CPU.

The danger list (`library/hazards.json`, used by the answer self-check) is cut to the passages in your library, as `scripts/make-stick.sh` does for a real stick, so the seed pack keeps only a few entries.

## Maps and voice input

Neither is in the script. Maps: `docs/maps.md` builds the world overview and region add-ons with `map-build`; put the output in `dev-stick/maps/`. Voice input: `scripts/fetch-speech.sh` lays out the speech engine, and the speech model goes in `models/` with a `speech` entry in `models/manifest.json` (copy it from `packaging/models/manifest.json`).

## Without a stick

`cd ui && npm run dev` runs the UI against a mock server with canned answers, and `npm run dev:library-only` mocks a stick with no model. Neither needs `dev-stick/`.

## Good to know

- A build from source has no update keys, so the Update screen lists update files but cannot read them. That is expected.
- To start over, delete `dev-stick/` (or just `dev-stick/data/` to clear chats and settings).
- To fetch an engine again, delete its folder and run the script.
- `scripts/make-stick.sh` is something else: it builds a full stick image from these parts, for a real drive.
