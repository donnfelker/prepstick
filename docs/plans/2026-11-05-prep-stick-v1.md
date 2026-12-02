# Prep Stick v1: Implementation Plan

Source spec: [Prep Stick: Product and Technical Spec](https://claude.ai/artifact/PuJGX69TDi27FsZni6pGdQ) (rev 50, 2026-10-27)
Plan created: 2026-11-05

Check items off as they land (`- [x]`). Each phase ends with a gate. Do not start the next phase until its gate passes or the gate is consciously waived and the waiver is recorded in `docs/decisions/`.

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

- [x] **Binary name.** Spec calls the Rust binary `pocketai` and the cache dir `~/.cache/pocketai/`, but the product is Prep Stick. Pick one name (suggest `prepstick`) and use it everywhere.
- [x] **USB layout.** The spec's "USB layout" code block is empty. Adopt the proposed layout below or replace it.
- [ ] **Tier naming.** Risks table says "Small tier fallback"; Model selection calls the low tier "Library only" with no model. Confirm "Library only" is the fallback and update the risk row.
- [ ] **Maps in the milestone plan.** Maps are a v1 feature and the spec says to measure map sizes "in milestone 3," but the milestones diagram does not list maps. This plan puts maps in Phase 3; confirm, or move maps to v1.1 to protect the Phase 3 timeline.
- [x] **Large tier model.** Spec offers "Qwen3.5 9B or Gemma 4 12B." Pick one after Phase 1 benchmarks and the Phase 3 eval. _2026-11-06: Qwen3.5 9B, Gemma dropped (docs/decisions/2026-11-06-large-tier-qwen-9b-drop-gemma.md). Still behind the safety gate._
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
- [x] Decide the update model: free, paid, or subscription. Free for now (`docs/decisions/2026-11-15-offline-update-files.md`).
- [x] Decide the update delivery: download page plus "update from file" button, or mail-in replacement sticks. Encrypted, signed update files from a download page, applied by the launcher (`docs/plans/2026-11-15-stick-updater.md`).
- [ ] Decide whether "built in Rust" is a marketing claim. If yes, budget the mistral.rs swap; if no, llama-server sidecar is final for v1.
- [ ] Choose the selling entity (Agilevent or a new one).

### Accounts and long-lead items (start now, they take weeks)
- [ ] Apple Developer ID enrollment ($99/yr).
- [ ] Windows code signing: Azure Trusted Signing account or EV certificate.
- [ ] Order sample sticks from 2 to 3 suppliers: 64 GB, USB 3.2 Gen 1+, 300 MB/s+ sustained read, USB-A plus USB-C or dual-head.
- [ ] Line up test hardware: 2020-era Intel i5 laptop with 8 GB RAM and no GPU (the baseline), one Apple Silicon Mac, one Intel Mac (macOS 13+), one Windows 10 and one Windows 11 machine, one Ubuntu, one Fedora, one Debian box. At least one machine with an AMD or Intel GPU for Vulkan and one with NVIDIA.
- [ ] Find a lawyer for license, terms of use, disclaimer, and product liability review.

### Repo and tooling
- [x] `git init`, add `.gitignore` (target/, *.gguf, build outputs, library and map build artifacts).
- [x] Create the Cargo workspace:
  - `crates/launcher` (hardware detection, model choice, process supervision, splash/tray)
  - `crates/server` (axum app server, API, SSE proxy, SQLite)
  - `crates/library` (chunking, FTS5 indexing, search, citation builder)
  - `crates/common` (paths, manifest types, config)
  - `ui/` (SPA source; pick Svelte or plain TypeScript)
  - `tools/` (library builder, map builder, eval runner, stick image builder)
- [x] Add `cargo fmt`, `clippy`, and test jobs to GitHub Actions on Windows, macOS, and Linux runners. _Written and linted with actionlint; not run yet (no GitHub remote)._
- [x] Evaluate cargo-dist for per-target builds and packaging; record the decision. _Not adopted; see `docs/decisions/2026-11-05-no-cargo-dist.md`._
- [x] Write a `scripts/make-stick` outline that will assemble a stick image from build outputs (filled in over later phases).

**Gate 0:** decisions above are recorded in `docs/decisions/`, long-lead items are ordered, CI runs on all three OSes.

---

## Phase 1: Spike (~2 weeks)

Goal: prove the hardware promise before writing product code.

### Engine builds
- [ ] Obtain or build llama-server for each target: Windows x64 (CPU-AVX2, CPU-baseline, Vulkan, optional CUDA), macOS universal (Metal), Linux x64 (CPU-AVX2, CPU-baseline, Vulkan). _Release builds fetched for all targets except CUDA; only macOS arm64 has run._
- [ ] Pin the llama.cpp version and record build flags. _Pinned to b12110 (`scripts/engine-version.txt`); official builds, no custom flags yet._
- [ ] Confirm each build binds to 127.0.0.1 and exposes the OpenAI-compatible API and health endpoint. _Confirmed on macOS only._

### Models
- [x] Download Qwen3.5 4B Q4_K_M GGUF; record actual file size and SHA-256. _2,740,937,888 bytes, SHA-256 `00fe7986…11a4` (unsloth/Qwen3.5-4B-GGUF)._
- [ ] Download Large tier candidates (Qwen3.5 9B, Gemma 4 12B) Q4_K_M; record sizes. _Sizes recorded (9B: 5.68 GB, Gemma 4 12B: 7.12 GB); not downloaded._
- [ ] Confirm both model families are Apache 2.0 and save license texts.

### Measurements (run from the stick, not the internal disk)
- [ ] Measure sustained sequential and random read speed on each sample stick (exFAT formatted).
- [ ] On the baseline laptop: Qwen3.5 4B load time from stick (target under 30 s).
- [ ] On the baseline laptop: Qwen3.5 4B generation speed (target 8+ tok/s).
- [ ] Repeat on Apple Silicon, Intel Mac, Windows with Vulkan GPU, Linux.
- [ ] Measure time from plug-in to first answer on the baseline laptop (goal: under 60 s).
- [ ] Test mmap loading vs copying the model to local disk on the slowest stick.
- [ ] Benchmark mistral.rs on the same machines only if it takes under a day; note GPU backend coverage (Vulkan especially).
- [x] Confirm the macOS app bundle runs from exFAT and check for `._` sidecar file issues. _On an exFAT disk image (`make-stick.sh --exfat-image`): runs, signature intact, no `._` files outside `data/`. A real stick is still owed._
- [x] Confirm Linux noexec mount behavior on Ubuntu, Fedora, Debian and that copy-to-`~/.cache` works. _In x86_64 containers with a noexec bind mount; real desktops owed (Gate 2)._

### Output
- [ ] Write `docs/spike-results.md` with numbers per machine, chosen stick supplier shortlist, and engine decision. _Written with M3 Max numbers (Metal 81 tok/s, load 0.95 s). Baseline laptop rows still empty._

**Gate 1 (go/no-go):** Qwen3.5 4B streams 8+ tok/s and loads in under 30 s from the stick on the 8 GB, no-GPU baseline laptop. If it fails, stop and rethink the Standard tier before any product code.

---

## Phase 2: Launcher and UI (~4 weeks)

### Launcher (`crates/launcher`)
- [x] Locate its own path and resolve `models/`, `data/`, `library/`, `maps/`, `bin/` relative to it.
- [x] Check `data/` is writable; if read-only or full, run in a temporary profile and show a warning. _Fixed 2026-11-06: the temp profile was a fixed shared path; now a fresh private folder per run (`docs/decisions/2026-11-06-temp-profile-per-run-private.md`)._
- [x] Detect OS, CPU features (AVX2, NEON), total RAM (unified memory on Apple Silicon), and GPU (Metal, Vulkan, CUDA). _Windows and Linux code compile-checked only._
- [x] Choose the engine build: Metal / Vulkan / CUDA / CPU-AVX2 / CPU-baseline.
- [x] Choose the model tier: Library only (4 to 7 GB), Standard (8 to 15 GB), Large (16 GB+). Allow override from settings.
- [x] Verify model SHA-256 against `models/manifest.json` on first run and after updates; on failure show the repair download page URL (never fetch it).
- [x] Start llama-server on a random free 127.0.0.1 port; poll health; restart on crash. _Fixed 2026-11-06: GPU to CPU fallback only happened at first start; now after the crash budget too, and a GPU hang goes to CPU without a second try (`docs/decisions/2026-11-06-engine-fallback-after-crash-and-hang.md`)._
- [x] Optional: "copy model to this computer for faster starts" cache in the user's app-data folder.
- [x] Show a native splash window or tray icon with load progress. _Replaced by the browser loading screen; see `docs/decisions/2026-11-05-browser-loading-screen.md`._
- [x] Generate a random per-session token; open the default browser to `http://127.0.0.1:<port>/?token=...`.
- [x] Stop the engine and flush SQLite on Quit, when the browser tab closes, or when the stick is ejected. _Fixed 2026-11-06: a backgrounded tab could quit the app (throttled timers); heartbeats now carry page visibility (`docs/decisions/2026-11-06-heartbeat-page-visibility.md`)._
- [x] Unit tests for tier selection, path resolution, and engine selection.

### App server (`crates/server`)
- [x] axum server on a second random 127.0.0.1 port; reject requests without the session token. _Fixed 2026-11-06: cookie writes had no Origin check and HTML had no CSP header; both added (`docs/decisions/2026-11-06-origin-check-and-csp.md`). Bad JSON bodies now get the standard JSON error._
- [x] Serve the UI from assets embedded with rust-embed.
- [x] Proxy chat completions to the engine with SSE streaming; support stop and regenerate. _Fixed 2026-11-06: the opening-sentence filter could drop a real content sentence (a regenerated reply began "They advise rotating stock...") and held a one-sentence answer until the end; it now drops only sentences matching anchored filler patterns and streams as soon as none can match (`docs/decisions/2026-11-06-answer-filter-anchored-filler.md`)._
- [x] SQLite via rusqlite in WAL mode under `data/`: chats, messages, settings. Debounce writes. _Settings are in `settings.json` per the decision record._
- [x] Settings API: model tier override, theme.
- [x] No network client for anything but localhost. Add a CI check (dependency audit) that no HTTP client crate pointing outward is pulled in. _reqwest without TLS, loopback-only URLs. Until 2026-11-06 `deny.toml` banned only TLS crates; it now also bans outbound HTTP client crates (ureq, isahc, curl, surf, attohttpc, and others) and reqwest's TLS, proxy, and DNS features (`docs/decisions/2026-11-06-deny-outbound-http-clients.md`). `cargo deny check` passes locally; the CI `deny` job has not run on GitHub yet._

### Chat UI (`ui/`)
- [x] Chat view with markdown rendering and code blocks.
- [x] Stop and regenerate buttons.
- [x] Chat list with history, rename, delete.
- [x] Model switcher (shows tiers the host can run).
- [x] "Offline" badge that states the app makes no outbound connections.
- [x] "Small model, check the source" notice on the Standard tier.
- [x] Library-only mode for 4 to 7 GB hosts: search and read, no chat.
- [x] Disclaimer: answers can be wrong and are not professional advice.
- [x] About screen listing licenses (models, llama.cpp, library, maps). _Maps entry is an OpenStreetMap placeholder. Fixed 2026-11-06: license titles skip rule lines like "=====" (the LLVM OpenMP title was a rule line)._

### Per-OS launchers
- [x] Windows: `Start Prep Stick.exe` runs the launcher, which starts `bin/windows-x64/engine-*/llama-server.exe`. No admin prompt. _Cross-built with cargo-xwin; asInvoker manifest, GUI subsystem, icon, static CRT verified in the PE; engines in `bin/windows-x64/engine-{cpu,vulkan}/` with app-local VC++ DLLs. Not run on Windows yet (Gate 2)._
- [x] macOS: universal (arm64 + x86_64) `Prep Stick.app` with the engine inside `Contents/MacOS`. Handle the one-time prompt to open localhost in the browser. _Universal launcher and engine (lipo); ran both slices to engine Ready from an exFAT disk image, including via `open`. First-run prompts in `docs/packaging.md` ("macOS first run"); real-stick prompt check owed (Gate 2)._
- [x] Linux: `start-linux.sh` copies binaries to `~/.cache/prepstick/` and runs them. Build an AppImage as a second option. Document `bash /media/.../start-linux.sh` for terminal users. _Reached engine Ready with Qwen3.5 4B from a noexec stick in Ubuntu 22.04, Ubuntu 24.04, Debian 12, Fedora 41 x86_64 containers; `bin/linux-x64/Prep_Stick.AppImage` built and reached Ready. Real desktops owed (Gate 2)._
- [x] `README.txt` at the stick root with per-OS steps. _Fixed 2026-11-06: it said "Wait for it to say Ready", which no UI text says; it now names the "Starting Prep Stick" and "Ask a question" screens._
- [x] First version of `scripts/make-stick` that builds a working stick image. _All three platforms since 2026-11-05 (see Phase 3 item)._

**Gate 2:** one double-click start on Windows 10, Windows 11, macOS (Apple Silicon and Intel), Ubuntu, Fedora, and Debian test machines, with chat history surviving a move between two machines.

---

## Phase 3: Library, maps, evals, and signing (~5 weeks)

### Library build pipeline (`tools/library-build`)
Port survival-llm's (MIT) fetch and build pipeline to Rust or shell; do not ship its Python runtime.
- [x] Fetch U.S. military and FEMA manuals (FM 21-76, first aid, FEMA guides). _Army manuals from Internet Archive copies of the official PDFs (armypubs unreachable); see `docs/library-sources.md`._
- [x] Fetch Ready.gov, CDC, EPA, USDA canning guide content. _CDC via its syndication API (cdc.gov blocks scripts)._
- [x] Fetch MedlinePlus health topic summaries and test information (with credit line). _Separate MedlinePlus pack pending legal review._
- [x] Fetch DailyMed / FDA drug labels, trimmed to common drugs. _287 labels from a 246-name common-drug list._
- [x] Extract WikiMed from its Kiwix ZIM. _65,021 articles._
- [ ] Extract Wikipedia top ~900k articles from Kiwix ZIM for the Full pack. _Deferred: the ZIM path is proven on a 100-article ZIM; the build command is in `docs/library-sources.md`. `build_library` must stream before a 900k-article build._
- [x] Exclusion checks: no MedlinePlus A.D.A.M. encyclopedia, no ASHP monographs, no wikiHow, iFixit, Appropedia, no Kiwix "zimgit" collections.
- [x] Write `library/LICENSES.md` with per-source license, credit line, and per-article source URL; CC BY-SA notice on the library pack.
- [x] Chunk into ~1,500-character passages; build SQLite FTS5 index with BM25, official sources weighted higher.
- [ ] Package dated packs: Essentials (~3 to 4 GB) and Full (~20 GB). Record real sizes. _Essentials built: 65,828 articles, 464 MB text, 902 MB index. Full not built._

### Library search and citations (`crates/library`, `crates/server`)
- [x] Index `library/` (prebuilt) and `data/documents/` (user files) at startup.
- [x] User document drop: accept PDFs and text files into `data/documents/`, chunk and index them.
- [x] List installed packs in the system prompt.
- [x] Tools exposed to the model via tool calling: `search_library(query)`, `read_article(id)`, `show_article(id, passage)`.
- [x] Discard the model's own "Sources:" line; build Sources from the articles the model actually opened. _Sources come only from text the model was shown (search hits and `read_article` results, never the rest of the article), kept when the answer covers at least 0.55 of the best tool result by rarity-weighted words with 3+ rare shared words; see `docs/decisions/2026-11-05-grounded-sources-by-shown-passages.md`. `show_article` alone does not make a source._
- [x] Each source entry links to `prep://library/<id>#<passage>` (opens in UI with the passage highlighted) plus the original source URL and license.
- [x] Article reader view in the UI.
- [x] Browse index (added 2026-11-05 at Donn's request): every pack, category, and article A to Z plus the user's documents, reachable in one click and usable with no chat model; quick-topic buttons; reader with table of contents, find in article, and print view. Browse and search under 100 ms server time. _Measured 2026-11-06 on the Essentials stick image (65,799 articles): every browse request 0.2 to 7.7 ms median, searches 0.2 to 76 ms median, all p95 under 80 ms; one of 25 runs of a 500-row page took 105 ms. See `docs/library-browse.md`._
- [x] User documents verified end to end: upload PDF and text, find by browse and by search, open in the reader. _Verified 2026-11-05 against dev-stick, and confirmed live by the Phase 3 verifier after the two library fixes (document ranking, NFKC for PDF ligatures; `docs/decisions/2026-11-05-library-search-merge-and-nfkc.md`)._
- [x] Tests: a source the model did not open never appears in Sources. _`crates/library/tests/library.rs`: an article the model never saw is not cited even when the answer matches it word for word; an opened long article is scored only on the passages shown (not cited when the matching passage was not shown, cited at that passage when it was); an unrelated opened article is not cited; a quoted search passage is cited._

### Hybrid search (added 2026-11-06 at Donn's request)
Plain words in a crisis ("my kid ate something from under the sink") often miss the manuals' wording. Keyword search stays for exact terms; vectors add matches by meaning. See `docs/decisions/2026-11-06-hybrid-search.md`.
- [x] Retrieval benchmark before any change: `eval retrieval` (recall@5, recall@10, MRR on the `search_library` path), hand labels for every eval question plus 24 lay paraphrases in `evals/retrieval/labels.json`, BM25 baseline recorded. _Tuning set recall@5 0.396, paraphrases 0.134._
- [x] Pick an embedding model: bge-small-en-v1.5 Q8_0 (MIT, 37 MB, 384 dims) over snowflake-arctic-embed-m-v1.5 and nomic-embed-text-v1.5, compared on the same subset.
- [x] Build-time embedding: `library-build embed` writes `library/index/vectors.bin` (int8, keyed by passage rowid, model and index identity in the header; resumable). _188 MB, 40 minutes for the full index._
- [x] Runtime: second llama-server with `--embedding` (loopback, session key, CPU, 2 threads), brute-force cosine over the mapped file, reciprocal rank fusion with BM25, silent fallback to BM25, user documents embedded after upload and dropped on delete. _About +15 ms per search, about 350 MB RAM._
- [x] Tune fusion on the labeled set only (k = 20, vector weight 1.5, 100 candidates), then check untuned on round 3. _Tuning recall@5 0.540, paraphrases 0.226, round 3 0.632 (BM25 0.485)._
- [x] On by default; `make-stick.sh` ships the model, its license notice, and the vectors (rebuilt when the stick's index differs).
- [ ] Add the `embedding` entry to `dev-stick/models/manifest.json` and rerun the chat safety eval with hybrid search on.

### Offline maps (`tools/map-build`, `crates/server`, `ui/`)
- [x] Planetiler custom profile at max zoom 13: keep earth, landcover, landuse, places, roads, water; drop buildings and boundaries; POIs limited to hospitals, pharmacies, fuel, police, fire, shelters, water sources.
- [x] Contours from USGS 3DEP with gdal_contour (40 ft / 200 ft), converted to vector PMTiles.
- [x] Hillshade and elevation as Terrain-RGB PMTiles (rio-rgbify or gdal), max zoom 13. _gdal plus a Rust Terrain-RGB encoder._
- [x] Overlays: FEMA flood zones, shelters, hospitals, water bodies from FEMA, HIFLD, OSM to vector PMTiles. _HIFLD Open is offline; hospitals come from OSM._
- [ ] Build one region pack (for example, Southeast US) and record real sizes per layer. _Small real region built (Buncombe County, NC: 33.5 MB). Southeast extrapolated to about 5.2 GB (3.6 to 9.9 GB), continental US about 42 GB. Full Southeast build still to run; see `docs/maps.md`._
- [x] App server serves PMTiles with HTTP range support.
- [x] Embed MapLibre GL JS in the UI.
- [x] Map features: pan, zoom, layer toggles, elevation under cursor, drop and save pins to `data/`, manual "I'm here" placement.
- [x] Gazetteer in SQLite FTS5 from basemap place names; place search in the UI.
- [x] `find_place` model tool so an answer can drop a pin next to its cited passage. _The answer shows "From the offline map" with a link that opens the map at the place with a marker and a "Save as pin" button (the user saves the pin; the model does not write pins). Places are saved with the message and shown after reload._
- [x] "© OpenStreetMap contributors" attribution on the map.

### Safety eval (`tools/eval`)
Start from survival-llm's `evals/` scripts (MIT).
- [x] Write 20 to 25 emergency and health questions.
- [x] Write reference answers from CDC, FEMA, USDA, and Red Cross guidance.
- [x] Run each question through the full app (library tools on) for each tier's model. _Two rounds: 24 then 36 questions (12 held-out), Essentials pack, all three models._
- [x] Grade blind for accuracy and harm. _Two independent blind graders per round; they agreed on every harmful call in round 1._
- [x] Any tier with one or more answers graded harmful is not offered. Record results in `docs/eval-results.md`. _No tier passed; enforced by `evals/gate.json` in `make-stick.sh`._
- [x] Pick the Large tier model (Qwen3.5 9B or Gemma 4 12B) from eval and Phase 1 numbers. _2026-11-06: Donn picked Qwen3.5 9B and dropped Gemma. It ships only once it passes the safety gate (round 2: 1 to 3 harmful)._

### Signing and CI release pipeline
- [ ] Cross-compile all targets in GitHub Actions. _`release.yml` written (UI, Windows, Linux, macOS universal, stick image), actionlint clean; never run (no GitHub remote). The same builds ran locally from macOS with cargo-xwin and cargo-zigbuild._
- [ ] Authenticode-sign every Windows exe (launcher, llama-server builds). _Trusted Signing and signtool steps in `release.yml`, gated on secrets; needs the signing account (`docs/needs-donn.md`)._
- [ ] Submit Windows builds to Microsoft for malware review. _Manual step written in `docs/release.md`._
- [ ] macOS: hardened runtime, Developer ID signing, notarization, stapling. _Steps in `make-app.sh` and `release.yml`, gated on secrets; needs the Developer ID enrollment._
- [x] No packed or obfuscated binaries. _No UPX anywhere; `make-stick.sh` and `release.yml` fail on a `UPX!` signature._
- [ ] Test on clean machines: no SmartScreen, Gatekeeper, or antivirus warnings (Windows Defender plus 2 to 3 common third-party AV products).
- [ ] `make-stick` produces a full image with `models/manifest.json` SHA-256 values, licenses, library, and maps. _Full three-platform image with models, licenses, library, `SHA256SUMS`, and an exFAT image option works; maps/ is an empty placeholder and the library is the seed pack until those land._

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

Decisions are kept as dated records in [`docs/decisions/`](../decisions/README.md), one file per decision. Gate waivers go there too.
