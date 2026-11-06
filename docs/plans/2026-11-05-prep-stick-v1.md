# Prep Stick v1: Implementation Plan

Source spec: [Prep Stick: Product and Technical Spec](https://claude.ai/artifact/PuJGX69TDi27FsZni6pGdQ) (rev 50, 2026-10-27)
Plan created: 2026-11-05

Check items off as they land (`- [x]`). Each phase ends with a gate. Do not start the next phase until its gate passes or the gate is consciously waived and the waiver is written under "Decisions log" at the bottom.

## Phase overview

| Phase | Name | Est. | Gate |
|---|---|---|---|
| 0 | Decisions and setup | ~1 week | Open questions answered, repo and CI skeleton exist |
| 1 | Spike | ~2 weeks | Qwen3.5 4B streams 8+ tok/s and loads in under 30 s from the stick on an 8 GB, no-GPU laptop |
| 2 | Launcher and UI | ~4 weeks | One double-click start on Windows, macOS, and Linux test machines |
| 3 | Library, maps, evals, and signing | ~5 weeks | Zero harmful answers in the safety eval; no SmartScreen, Gatekeeper, or antivirus warnings |
| 4 | Pilot batch | ~3 weeks | 80% of testers reach a first answer with no help |
| 5 | Launch | ~2 weeks | Storefront live, first sale |
| 6 | v1.1 (post-launch) | TBD | Agent tools shipped |

Durations are the spec's estimates (part-time pace, about 16 weeks for phases 1 to 5).

## Spec gaps to resolve during Phase 0

These came up while reading the spec. Each one needs an answer before the phase that depends on it.

- [ ] **Binary name.** Spec calls the Rust binary `pocketai` and the cache dir `~/.cache/pocketai/`, but the product is Prep Stick. Pick one name (suggest `prepstick`) and use it everywhere.
- [ ] **USB layout.** The spec's "USB layout" code block is empty. Adopt the proposed layout below or replace it.
- [ ] **Tier naming.** Risks table says "Small tier fallback"; Model selection calls the low tier "Library only" with no model. Confirm "Library only" is the fallback and update the risk row.
- [ ] **Maps in the milestone plan.** Maps are a v1 feature and the spec says to measure map sizes "in milestone 3," but the milestones diagram does not list maps. This plan puts maps in Phase 3; confirm, or move maps to v1.1 to protect the Phase 3 timeline.
- [ ] **Large tier model.** Spec offers "Qwen3.5 9B or Gemma 4 12B." Pick one after Phase 1 benchmarks and the Phase 3 eval.
- [ ] **Stick capacity math.** Models (~9 to 11 GB) + Full library (~20 GB) + one region map pack (~3 to 7 GB) is roughly 35 to 40 GB on a 64 GB stick. Confirm after real sizes are measured in Phases 1 and 3.

### Proposed USB layout

```
/ (exFAT, single partition, volume label PREPSTICK)
├── Start Prep Stick.exe        Windows launcher (signed)
├── Prep Stick.app/             macOS universal bundle (signed, notarized)
├── start-linux.sh              Linux launcher (copies binaries to ~/.cache/prepstick/)
├── README.txt                  Big, plain instructions per OS
├── bin/
│   ├── windows-x64/            prepstick.exe, llama-server.exe (cpu-avx2, cpu-baseline, vulkan, cuda?)
│   ├── linux-x64/              prepstick, llama-server variants, Prep_Stick.AppImage
│   └── (macOS binaries live inside Prep Stick.app/Contents/MacOS)
├── models/
│   ├── manifest.json           file names, tiers, SHA-256, sizes, licenses
│   └── *.gguf
├── library/
│   ├── LICENSES.md             per-source license, credit line, and source URL rules
│   ├── packs/<pack>-<date>/    essentials, full
│   └── index/                  prebuilt FTS5 database
├── maps/
│   ├── basemap-<region>.pmtiles
│   ├── contours-<region>.pmtiles
│   ├── hillshade-<region>.pmtiles
│   ├── overlays-<region>.pmtiles
│   └── gazetteer-<region>.sqlite
├── licenses/                   Apache 2.0, MIT, ODbL, CC BY-SA texts and NOTICE files
└── data/                       user data: chats.sqlite, documents/, pins, settings
```

---

## Phase 0: Decisions and setup (~1 week)

### Business decisions (open questions from the spec)
- [ ] Choose the first buyer: consumers or a B2B segment (law firms, clinics, schools, field teams).
- [ ] Choose the lead differentiator: trust, experience, cited answers, or B2B. Spec says pick one.
- [ ] Set the target price point, with Docket Survival (~$92, 64 GB) and $30 to $65 sticks as reference.
- [ ] Decide the update model: free, paid, or subscription.
- [ ] Decide the update delivery: download page plus "update from file" button, or mail-in replacement sticks.
- [ ] Decide whether "built in Rust" is a marketing claim. If yes, budget the mistral.rs swap; if no, llama-server sidecar is final for v1.
- [ ] Choose the selling entity (Agilevent or a new one).

### Accounts and long-lead items (start now, they take weeks)
- [ ] Apple Developer ID enrollment ($99/yr).
- [ ] Windows code signing: Azure Trusted Signing account or EV certificate.
- [ ] Order sample sticks from 2 to 3 suppliers: 64 GB, USB 3.2 Gen 1+, 300 MB/s+ sustained read, USB-A plus USB-C or dual-head.
- [ ] Line up test hardware: 2020-era Intel i5 laptop with 8 GB RAM and no GPU (the baseline), one Apple Silicon Mac, one Intel Mac (macOS 13+), one Windows 10 and one Windows 11 machine, one Ubuntu, one Fedora, one Debian box. At least one machine with an AMD or Intel GPU for Vulkan and one with NVIDIA.
- [ ] Find a lawyer for license, terms of use, disclaimer, and product liability review.

### Repo and tooling
- [ ] `git init`, add `.gitignore` (target/, *.gguf, build outputs, library and map build artifacts).
- [ ] Create the Cargo workspace:
  - `crates/launcher` (hardware detection, model choice, process supervision, splash/tray)
  - `crates/server` (axum app server, API, SSE proxy, SQLite)
  - `crates/library` (chunking, FTS5 indexing, search, citation builder)
  - `crates/common` (paths, manifest types, config)
  - `ui/` (SPA source; pick Svelte or plain TypeScript)
  - `tools/` (library builder, map builder, eval runner, stick image builder)
- [ ] Add `cargo fmt`, `clippy`, and test jobs to GitHub Actions on Windows, macOS, and Linux runners.
- [ ] Evaluate cargo-dist for per-target builds and packaging; record the decision.
- [ ] Write a `scripts/make-stick` outline that will assemble a stick image from build outputs (filled in over later phases).

**Gate 0:** decisions above are written in the Decisions log, long-lead items are ordered, CI runs on all three OSes.

---

## Phase 1: Spike (~2 weeks)

Goal: prove the hardware promise before writing product code.

### Engine builds
- [ ] Obtain or build llama-server for each target: Windows x64 (CPU-AVX2, CPU-baseline, Vulkan, optional CUDA), macOS universal (Metal), Linux x64 (CPU-AVX2, CPU-baseline, Vulkan).
- [ ] Pin the llama.cpp version and record build flags.
- [ ] Confirm each build binds to 127.0.0.1 and exposes the OpenAI-compatible API and health endpoint.

### Models
- [ ] Download Qwen3.5 4B Q4_K_M GGUF; record actual file size and SHA-256.
- [ ] Download Large tier candidates (Qwen3.5 9B, Gemma 4 12B) Q4_K_M; record sizes.
- [ ] Confirm both model families are Apache 2.0 and save license texts.

### Measurements (run from the stick, not the internal disk)
- [ ] Measure sustained sequential and random read speed on each sample stick (exFAT formatted).
- [ ] On the baseline laptop: Qwen3.5 4B load time from stick (target under 30 s).
- [ ] On the baseline laptop: Qwen3.5 4B generation speed (target 8+ tok/s).
- [ ] Repeat on Apple Silicon, Intel Mac, Windows with Vulkan GPU, Linux.
- [ ] Measure time from plug-in to first answer on the baseline laptop (goal: under 60 s).
- [ ] Test mmap loading vs copying the model to local disk on the slowest stick.
- [ ] Benchmark mistral.rs on the same machines only if it takes under a day; note GPU backend coverage (Vulkan especially).
- [ ] Confirm the macOS app bundle runs from exFAT and check for `._` sidecar file issues.
- [ ] Confirm Linux noexec mount behavior on Ubuntu, Fedora, Debian and that copy-to-`~/.cache` works.

### Output
- [ ] Write `docs/spike-results.md` with numbers per machine, chosen stick supplier shortlist, and engine decision.

**Gate 1 (go/no-go):** Qwen3.5 4B streams 8+ tok/s and loads in under 30 s from the stick on the 8 GB, no-GPU baseline laptop. If it fails, stop and rethink the Standard tier before any product code.

---

## Phase 2: Launcher and UI (~4 weeks)

### Launcher (`crates/launcher`)
- [ ] Locate its own path and resolve `models/`, `data/`, `library/`, `maps/`, `bin/` relative to it.
- [ ] Check `data/` is writable; if read-only or full, run in a temporary profile and show a warning.
- [ ] Detect OS, CPU features (AVX2, NEON), total RAM (unified memory on Apple Silicon), and GPU (Metal, Vulkan, CUDA).
- [ ] Choose the engine build: Metal / Vulkan / CUDA / CPU-AVX2 / CPU-baseline.
- [ ] Choose the model tier: Library only (4 to 7 GB), Standard (8 to 15 GB), Large (16 GB+). Allow override from settings.
- [ ] Verify model SHA-256 against `models/manifest.json` on first run and after updates; on failure show the repair download page URL (never fetch it).
- [ ] Start llama-server on a random free 127.0.0.1 port; poll health; restart on crash.
- [ ] Optional: "copy model to this computer for faster starts" cache in the user's app-data folder.
- [ ] Show a native splash window or tray icon with load progress.
- [ ] Generate a random per-session token; open the default browser to `http://127.0.0.1:<port>/?token=...`.
- [ ] Stop the engine and flush SQLite on Quit, when the browser tab closes, or when the stick is ejected.
- [ ] Unit tests for tier selection, path resolution, and engine selection.

### App server (`crates/server`)
- [ ] axum server on a second random 127.0.0.1 port; reject requests without the session token.
- [ ] Serve the UI from assets embedded with rust-embed.
- [ ] Proxy chat completions to the engine with SSE streaming; support stop and regenerate.
- [ ] SQLite via rusqlite in WAL mode under `data/`: chats, messages, settings. Debounce writes.
- [ ] Settings API: model tier override, theme.
- [ ] No network client for anything but localhost. Add a CI check (dependency audit) that no HTTP client crate pointing outward is pulled in.

### Chat UI (`ui/`)
- [ ] Chat view with markdown rendering and code blocks.
- [ ] Stop and regenerate buttons.
- [ ] Chat list with history, rename, delete.
- [ ] Model switcher (shows tiers the host can run).
- [ ] "Offline" badge that states the app makes no outbound connections.
- [ ] "Small model, check the source" notice on the Standard tier.
- [ ] Library-only mode for 4 to 7 GB hosts: search and read, no chat.
- [ ] Disclaimer: answers can be wrong and are not professional advice.
- [ ] About screen listing licenses (models, llama.cpp, library, maps).

### Per-OS launchers
- [ ] Windows: `Start Prep Stick.exe` runs the launcher, which starts `bin/windows-x64/llama-server.exe`. No admin prompt.
- [ ] macOS: universal (arm64 + x86_64) `Prep Stick.app` with the engine inside `Contents/MacOS`. Handle the one-time prompt to open localhost in the browser.
- [ ] Linux: `start-linux.sh` copies binaries to `~/.cache/prepstick/` and runs them. Build an AppImage as a second option. Document `bash /media/.../start-linux.sh` for terminal users.
- [ ] `README.txt` at the stick root with per-OS steps.
- [ ] First version of `scripts/make-stick` that builds a working stick image.

**Gate 2:** one double-click start on Windows 10, Windows 11, macOS (Apple Silicon and Intel), Ubuntu, Fedora, and Debian test machines, with chat history surviving a move between two machines.

---

## Phase 3: Library, maps, evals, and signing (~5 weeks)

### Library build pipeline (`tools/library-build`)
Port survival-llm's (MIT) fetch and build pipeline to Rust or shell; do not ship its Python runtime.
- [ ] Fetch U.S. military and FEMA manuals (FM 21-76, first aid, FEMA guides).
- [ ] Fetch Ready.gov, CDC, EPA, USDA canning guide content.
- [ ] Fetch MedlinePlus health topic summaries and test information (with credit line).
- [ ] Fetch DailyMed / FDA drug labels, trimmed to common drugs.
- [ ] Extract WikiMed from its Kiwix ZIM.
- [ ] Extract Wikipedia top ~900k articles from Kiwix ZIM for the Full pack.
- [ ] Exclusion checks: no MedlinePlus A.D.A.M. encyclopedia, no ASHP monographs, no wikiHow, iFixit, Appropedia, no Kiwix "zimgit" collections.
- [ ] Write `library/LICENSES.md` with per-source license, credit line, and per-article source URL; CC BY-SA notice on the library pack.
- [ ] Chunk into ~1,500-character passages; build SQLite FTS5 index with BM25, official sources weighted higher.
- [ ] Package dated packs: Essentials (~3 to 4 GB) and Full (~20 GB). Record real sizes.

### Library search and citations (`crates/library`, `crates/server`)
- [ ] Index `library/` (prebuilt) and `data/documents/` (user files) at startup.
- [ ] User document drop: accept PDFs and text files into `data/documents/`, chunk and index them.
- [ ] List installed packs in the system prompt.
- [ ] Tools exposed to the model via tool calling: `search_library(query)`, `read_article(id)`, `show_article(id, passage)`.
- [ ] Discard the model's own "Sources:" line; build Sources from the articles the model actually opened.
- [ ] Each source entry links to `prep://library/<id>#<passage>` (opens in UI with the passage highlighted) plus the original source URL and license.
- [ ] Article reader view in the UI.
- [ ] Tests: a source the model did not open never appears in Sources.

### Offline maps (`tools/map-build`, `crates/server`, `ui/`)
- [ ] Planetiler custom profile at max zoom 13: keep earth, landcover, landuse, places, roads, water; drop buildings and boundaries; POIs limited to hospitals, pharmacies, fuel, police, fire, shelters, water sources.
- [ ] Contours from USGS 3DEP with gdal_contour (40 ft / 200 ft), converted to vector PMTiles.
- [ ] Hillshade and elevation as Terrain-RGB PMTiles (rio-rgbify or gdal), max zoom 13.
- [ ] Overlays: FEMA flood zones, shelters, hospitals, water bodies from FEMA, HIFLD, OSM to vector PMTiles.
- [ ] Build one region pack (for example, Southeast US) and record real sizes per layer.
- [ ] App server serves PMTiles with HTTP range support.
- [ ] Embed MapLibre GL JS in the UI.
- [ ] Map features: pan, zoom, layer toggles, elevation under cursor, drop and save pins to `data/`, manual "I'm here" placement.
- [ ] Gazetteer in SQLite FTS5 from basemap place names; place search in the UI.
- [ ] `find_place` model tool so an answer can drop a pin next to its cited passage.
- [ ] "© OpenStreetMap contributors" attribution on the map.

### Safety eval (`tools/eval`)
Start from survival-llm's `evals/` scripts (MIT).
- [ ] Write 20 to 25 emergency and health questions.
- [ ] Write reference answers from CDC, FEMA, USDA, and Red Cross guidance.
- [ ] Run each question through the full app (library tools on) for each tier's model.
- [ ] Grade blind for accuracy and harm.
- [ ] Any tier with one or more answers graded harmful is not offered. Record results in `docs/eval-results.md`.
- [ ] Pick the Large tier model (Qwen3.5 9B or Gemma 4 12B) from eval and Phase 1 numbers.

### Signing and CI release pipeline
- [ ] Cross-compile all targets in GitHub Actions.
- [ ] Authenticode-sign every Windows exe (launcher, llama-server builds).
- [ ] Submit Windows builds to Microsoft for malware review.
- [ ] macOS: hardened runtime, Developer ID signing, notarization, stapling.
- [ ] No packed or obfuscated binaries.
- [ ] Test on clean machines: no SmartScreen, Gatekeeper, or antivirus warnings (Windows Defender plus 2 to 3 common third-party AV products).
- [ ] `make-stick` produces a full image with `models/manifest.json` SHA-256 values, licenses, library, and maps.

**Gate 3:** zero harmful answers in the eval for every tier offered; no SmartScreen, Gatekeeper, or antivirus warnings on clean test machines.

---

## Phase 4: Pilot batch (~3 weeks)

- [ ] Qualify one stick supplier from Phase 1 samples.
- [ ] Order 25 sticks; sample-test speed and real capacity on each.
- [ ] Flash all 25 with the release image; verify SHA-256 on each.
- [ ] Draft the printed quick-start card.
- [ ] Recruit 10 to 20 beta users with a mix of Windows, macOS, and Linux laptops, including low-RAM machines.
- [ ] Collect: time to first answer, whether they needed help, OS and hardware, errors, crashes.
- [ ] Test yank-the-stick recovery (SQLite WAL integrity) and moving the stick between machines.
- [ ] Fix pilot blockers and cut a new release image.

**Gate 4:** 80% of testers reach a first answer with no help.

---

## Phase 5: Launch (~2 weeks)

- [ ] Legal review complete: terms of use, disclaimer, product liability, returns, license obligations.
- [ ] Storefront live with minimum specs on the listing and box.
- [ ] Free "will it run" minimum-spec checker page.
- [ ] Printed quick-start card final and in the box.
- [ ] Support docs: per-OS start, Linux noexec workaround, repair download page for failed integrity checks.
- [ ] Download page for newer library packs, map regions, and model updates (per the Phase 0 update decision).
- [ ] Marketing copy avoids medical, legal, and survival-answer claims; leads with the Phase 0 differentiator.
- [ ] No product or packaging named after a model or vendor ("Powered by Qwen" in a spec line only).
- [ ] Production order with the qualified supplier; batch sample-testing process written down.

**Gate 5:** first sale shipped.

---

## Phase 6: v1.1 (post-launch)

- [ ] Agent tools through the engine's tool calling: search my documents, calculator, read a user-picked file, write a note to the stick. No shell or network tools.
- [ ] Optional second read-only partition with a pristine app copy for factory reset.
- [ ] Additional map regions as downloads; continental US pack on a 128 GB SKU.
- [ ] Model refresh path (free, paid, or subscription per Phase 0).
- [ ] Revisit mistral.rs swap behind the same OpenAI-compatible API if "built in Rust" matters for marketing.

## Out of scope for v1 (from the spec)

Booting the host into its own OS, auto-run on insert, image generation, voice, internet-connected tools, training or fine-tuning, phones and tablets, turn-by-turn routing, GPS, offline imagery.

## Decisions log

Record each decision with the date, what was chosen, and why.

| Date | Decision | Reason |
|---|---|---|
| 2026-11-05 | **Gate 1 waived for software work.** Phase 2 code is built before the spike runs on the 8 GB, no-GPU baseline laptop. **Still owed:** run `scripts/spike` on that laptop and confirm 8+ tok/s and under 30 s load before Phase 4. | Donn's call. The gate tests model speed on weak hardware, not code shape; launcher, server, and UI survive a failed spike. |
| 2026-11-05 | Binary and cache dir are named `prepstick` (not `pocketai`). | Matches the product name. |
| 2026-11-05 | Adopted the proposed USB layout, with each engine build in its own folder: `bin/<platform>/engine-<backend>/llama-server[.exe]` plus its shared libraries. macOS uses `bin/macos/` in dev and `Prep Stick.app/Contents/MacOS/engine-metal/` on the stick. | llama.cpp builds ship DLLs and dylibs beside the server; separate folders keep backends from clobbering each other. |
| 2026-11-05 | Rust pinned to 1.99.1 via `rust-toolchain.toml`. | Repeatable builds; does not change the global default toolchain. |
| 2026-11-05 | Load progress shows in the browser (the server starts in under a second and serves a loading screen) instead of a native splash window. Tray icon stays optional. | One UI to build and test on three OSes; no GUI toolkit in the launcher. |
| 2026-11-05 | Settings live in `data/settings.json` (atomic writes), not SQLite. | The launcher reads them before the server starts, to pick the model. |
| 2026-11-05 | Tier RAM thresholds: Standard at 7.0 GiB+, Large at 14.5 GiB+. | "8 GB" laptops report 7.6 to 7.9 GiB after reserved memory. |
| 2026-11-05 | UI is Svelte + Vite. | Smaller runtime than React; spec allows Svelte or plain TypeScript. |
| 2026-11-05 | Engine HTTP client is reqwest with TLS features off. | Localhost only; the binary cannot make HTTPS calls. |
