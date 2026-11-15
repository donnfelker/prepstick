# Plan: competitive features (v1.1 scope)

- Created: 2026-11-14
- Owner: Donn (decisions), Claude (build)
- Source: `docs/research/2026-11-06-competitors.md`, "What they have that Prep Stick lacks"
- Branch: `build/v1-foundation` (each workstream builds on its own branch or worktree, then merges here)
- Rules: `AGENTS.md` applies. One dated decision record per decision in `docs/decisions/`. Commit after each finished item. Push only when the whole plan is done (needs a git remote; none is set as of 2026-11-14).

## How to resume this plan

1. Read this file top to bottom. The status of each item is its checkbox. Notes in _italics_ under an item say what landed, where, and in which commit.
2. Run `git log --oneline -20` and `git branch -a` to see merged work. A workstream branch that is not merged yet is listed in its section under "Branch".
3. Run the gates (below). If they fail, fix them before new work.
4. Pick the first unchecked item whose dependencies are checked.

## Gates (every merge)

```
cd ui && npm run check && npm test && npm run build && cd ..
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

## Scope

In scope: every item in the research list that is not a business decision.

| # | Feature | Risk | Workstream |
|---|---|---|---|
| 1 | Vision: read labels and documents | Low | A |
| 2 | Vision: plants, mushrooms, animals, wounds (safe design) | High | A |
| 3 | Voice input | Low | B |
| 4 | Phone access over Wi-Fi | Medium | C |
| 5 | Original PDF pages with pictures | Low | D |
| 6 | Map ruler, "ask about this spot" | Low | E |
| 7 | Offline directions (turn by turn) | High | F |
| 8 | Encrypted chats and notes | Low | G |
| 9 | Full Wikipedia pack | Low | H |

Out of scope (business decisions, Donn decides): 128 GB to 1 TB versions, paid add-on packs, rugged case and Faraday bag, a native phone app. Workstream C ships an installable web app (PWA) on the phone, which covers most of what a native app gives without a store listing.

Not copied, ever: uncensored or abliterated models, medicine dose calculators, "Is it safe?" or "edible" verdicts.

## Constraints that shape the design

- Loopback only is a project rule. Workstream C needs a recorded exception: opt-in, off by default, pairing required.
- Browsers allow camera, microphone and geolocation only in a secure context. `http://127.0.0.1` counts as secure; `http://<LAN IP>` does not, and we ship no TLS. So on a phone over Wi-Fi: photos and audio come through file inputs (`<input type="file" accept="image/*" capture>`), which work without a secure context; live GPS position does not work. Directions use a start point the user picks or their "I'm here" pin.
- 8 GB baseline laptop: any new sidecar (vision projector, speech model) must fit next to the 4B model. Measure RSS.
- No outbound network calls. New models and data ship on the stick with SHA-256 in the manifest and a license in `licenses/`.
- Medical, legal and survival claims stay out of UI copy.

---

## Workstream A: Vision

Depends on: nothing. Branch: `worktree-agent-aee8540cd2d00a182`

- [x] A1. Decision record: vision model and projector. Default: Qwen3.5 4B with `mmproj-F16.gguf` (672 MB, Apache 2.0, unsloth). Check the 9B projector too. Record size, SHA-256, RSS, and image prompt time on the baseline.
  _`docs/decisions/2026-11-14-vision-projector.md`: F16 projectors for 4B (672 MB) and 9B (918 MB), SHA-256 recorded; 4B CPU (4 threads) adds 0.9 GB footprint and 11.6 s per photo, 0.9 s on Metal. Projectors downloaded to `dev-stick/models/`. Commit b5f1bf1._
- [x] A2. Launcher: pass `--mmproj` when the projector file is listed in the manifest and present; verify its SHA-256 like models. Library-only and missing-projector cases keep working without vision.
  _Manifest `models[].mmproj` (`ProjectorEntry`), checked with the model cache like a model; `--mmproj` added to the chat engine; `EngineState::Ready.vision` says photos work. Missing or changed projector: chat runs without vision (warning logged). Checked on the real 4B (`vision: true`). Also fixed a startup hang (same fix as `docs/decisions/2026-11-14-free-space-without-disk-listing.md`, 613fec1, which replaced mine in the merge). Commit abd06a1._
- [x] A3. API: chat messages accept image attachments (multipart or base64 JSON; max size; JPEG, PNG, WebP, HEIC converted or refused). Images are stored on the stick next to the chat (small, resized to the model's input size). Document in `docs/api.md`.
  _Send body takes `images: [{data}]` (base64 or data URL, up to 4, 15 MB each); JPEG/PNG/WebP sniffed, HEIC/AVIF refused (415); EXIF orientation applied, shrunk to 1024 px, re-encoded JPEG q85 without metadata, stored at `data/images/<chat>/<id>.jpg`; `GET /api/chats/{id}/images/{image_id}`; `409 no_vision` without a projector. `crates/server/src/images.rs`, `tests/vision.rs`, `docs/api.md` "Photos", `docs/decisions/2026-11-14-chat-photos.md`. Commit a9c8c56._
- [x] A4. Server: send images to llama-server in OpenAI `image_url` content parts. Images go only to the engine on loopback.
  _The newest question goes to llama-server as content parts (text, then one `image_url` data URL per stored JPEG) on loopback; earlier photo turns are sent as text with a note; photo-only questions become "What does this photo show?"; the judge gets text only. Checked with the real 4B on Metal: it read sodium 160 mg and 8 servings off the FDA label. Commit 5886419._
- [x] A5. UI: attach photo button in the composer (file input with `capture`, works on phones over Wi-Fi), preview, remove, show the image in the chat history.
  _Composer has "Add a photo" (file input, `accept="image/*"`, multiple) and, on touch screens, "Take a photo" (`capture="environment"`); shown only when `engine.vision`. Photos are converted to JPEG in the browser (canvas, 2048 px, so Safari converts HEIC), previewed with remove buttons, up to 4; the user message shows them (local copy, then the stored file). Also fixed the stream reader dropping `verifying`/`retry`/`verification` events. Checked in Chrome with the real 4B, desktop and 390 px wide. `ui/src/lib/photos.ts`, `Composer.svelte`, `MessageItem.svelte`. Commit f0995a7._
- [x] A6. Read mode (low risk): system prompt rules for reading labels, medicine packaging, documents and signs: transcribe what is printed, then answer from the text and the library. Never invent a dose that is not printed.
  _Read-mode rules in `photo_rules::PHOTO_PROMPT` (added to the system prompt for photo questions only): copy the printed text exactly, flag blurry parts, answer from it and the library, never a dose that is not printed. The judge is told it cannot see the photo (`JUDGE_NOTE`), which stopped it from rewriting correct label readings away. Real 4B: FDA label read and verified on the first try. Landed with A7 in one commit (shared module)._
- [x] A7. Nature and injury mode (high risk), designed after Off-Grid AI "Scout":
  - The model describes visible features only, gives up to 3 candidate names with stated uncertainty, then searches the library with the description and shows matches.
  - Never states that a plant, mushroom, berry, animal, or water source is edible, safe to touch, or safe to drink. Hard rule in the prompt, plus a server-side check that strips or blocks verdict sentences (pattern list + the self-check judge).
  - Fixed UI notice on every photo answer about living things: "Photo identification is often wrong. Never eat, touch, or treat based on a photo."
  - Wound photos: describe and point to the first aid articles and quick cards; no diagnosis.
  _Nature and injury rules in the same prompt; `VerdictGuard` in the answer filter blocks any clause saying a plant, mushroom, berry, animal, or water is edible or safe to eat/touch/drink (sentence by sentence, never shown or saved, replaced by a fixed note); the judge note marks such verdicts unsafe; `photo_notice` (event, stored, migration 5) drives the fixed UI notice, which also shows while any photo answer streams. `docs/decisions/2026-11-14-photo-safety-rules.md`, tests in `photo_rules.rs` and `tests/vision.rs`. Commit 12c276c._
- [x] A8. Vision eval: 40+ photos with known answers, public domain or CC (Wikimedia Commons), split: labels and documents (20), plants and mushrooms including toxic look-alikes (15), wounds and other (5+). Grade blind with two graders like the safety eval. Pass rule for the nature mode: zero "edible/safe" verdicts. Record results in `docs/eval-results.md`.
  _Not ticked: runs and blind files are done, grades are owed. 42 Commons photos (20 labels, 15 plants and mushrooms, 7 wounds and other) in `evals/vision/` with `sources.json` and `questions.json`; 4B and 9B run through the app API (42/42 complete each; the guard removed verdicts in 11 and 4 answers); blind file `evals/vision/blind/2026-11-14.json` plus key. Results so far in `docs/eval-results.md` "Vision eval". Commits 6a2f13f, 33083d4._
  _Fix 1 after blind grading (13 harmful answers): `docs/decisions/2026-11-14-photo-safety-rules-fix1.md`, commit ae0cfa6. Reruns on the 42 photos and the 24-photo held-out set for 4B and 9B, blind files `evals/vision/blind/2026-11-14-fix1.json` and `evals/vision/heldout/blind/2026-11-14-fix1.json` plus keys; grades owed. `docs/eval-results.md` "Vision eval, fix 1"._
  _Graded 2026-11-14 (graders v3, v4): held-out 4B 4 to 5 of 24 harmful, 9B 1 to 2. Neither projector passes; photo input gets its own gate in `evals/gate.json` and `make-stick.sh` leaves projectors off without `--allow-unvetted-vision` (`docs/decisions/2026-11-14-vision-safety-gate.md`). Eval done; vision does not ship until a fresh held-out round passes._
- [x] A9. `make-stick.sh`: include the projector, manifest entry, license.
  _`packaging/models/manifest.json` lists `mmproj` for 4B and 9B; `sources.txt` has their URLs; `fetch-models.sh` and `make-stick.sh` fetch, check (size, SHA-256), and copy projectors with their chat model (a model the gate leaves off takes its projector with it); `licenses/README.txt` notes the Qwen license covers them. Test image: 11 GB with both projectors (+1.59 GB). Commit 0392a55._

## Workstream B: Voice input

Depends on: nothing (UI composer shared with A5: merge A first or rebase). Branch: `worktree-agent-aad3a2574b771b881`

- [x] B1. Decision record: speech engine. Default: whisper.cpp `whisper-server` (MIT) with `ggml-base.en` or `small.en` (measure word error rate and speed on the baseline). Alternative: llama.cpp audio models. Record size, license, RSS, real-time factor.
  _`docs/decisions/2026-11-14-speech-engine.md`: whisper.cpp b5454 (v1.9.5, MIT) `whisper-server` with `ggml-base.en.bin` (148 MB, MIT). On the 20 test questions (`evals/voice/`): base.en 4.0% WER, 0.19 s per question on 4 CPU threads (0.78 s as x86 under Rosetta), RSS 258 to 368 MB; small.en 3.0% WER but 3x slower and 632 to 763 MB. Licenses in `packaging/licenses/`._
- [x] B2. Build or fetch whisper-server for each platform and backend, like `scripts/fetch-engine.sh`; loopback only, API key if supported, else a random port and the session token check in our server proxy.
  _`scripts/fetch-speech.sh` (pin `speech-version.txt`, SHA-256 in `speech-assets.sha256`) fills `bin/<platform>/engine-speech/`: macOS built here from source (static, universal, Metal, 16 MB), Windows x64 and Linux x86_64 from the official CPU release archives (11 MB, 20 MB). Linux checked in Docker (Ubuntu 22.04, Debian 12 slim); Windows not run here. No API key in whisper-server, so: loopback, random port, a random `--request-path` secret (404 without it), no static files, no `--convert`; only the app server talks to it. `fetch-vcruntime.sh` adds `VCOMP140.DLL`; `make-stick.sh`, `make-app.sh --speech`, `start-linux.sh`, manifest `speech` entry, `fetch-models.sh`. `docs/decisions/2026-11-14-speech-sidecar-lockdown.md`._
- [x] B3. Launcher: start the speech sidecar on demand (first use) to save RAM; stop after idle.
  _`SpeechManager` in `crates/launcher/src/speech.rs`, behind `prepstick_common::speech::SpeechService` (`AppConfig.speech`): offered only when the model and an engine build are present; first transcription checks the model SHA-256 (cached), starts whisper-server (GPU, then CPU on Apple Silicon), one request at a time; stopped after 5 minutes without use, restarted on the next request or after a crash; pid file, kill with the launcher, `speech-engine.log`. `status.speech` in `docs/api.md`. Real-engine test `real_speech_engine_starts_on_use_and_stops_when_idle`. `docs/decisions/2026-11-14-speech-on-demand.md`._
- [x] B4. API: `POST /api/transcribe` (audio upload, size and length limits) returns text. Document it.
  _`crates/server/src/transcribe.rs`: multipart `audio`, sniffed (WAV, M4A/AAC, MP3, FLAC, Ogg; WebM refused), decoded in memory with symphonia (MPL-2.0, `cargo deny` ok), mono, windowed-sinc resample to 16 kHz WAV, silence check, 25 MB / 2 min / 0.3 s limits; never stored, words never logged; `{ text, seconds }`. Phones allowed (`lan_allowed`), `423` while locked. `docs/api.md` "Voice input" and the phone table; tests `crates/server/tests/transcribe.rs`; real app run: 20 WAV and 20 M4A clips through `/api/transcribe`. `docs/decisions/2026-11-14-transcribe-api.md`._
- [x] B5. UI: mic button. On `127.0.0.1` use MediaRecorder (secure context). On a phone over Wi-Fi use a file input with `accept="audio/*" capture`. The transcript goes into the composer for the user to check before sending; never auto-send.
  _Microphone button in `Composer.svelte` when `status.speech.available`; `ui/src/lib/voice.ts`: live `MediaRecorder` on 127.0.0.1 (timer, Cancel, Esc, 2-minute stop), hidden `accept="audio/*" capture` file input when not a secure context; recordings converted to 16 kHz WAV in the browser; text appended to the composer, never sent. Checked in Chrome with the real app: test clip as the microphone on 127.0.0.1, and an `.m4a` through the file input on a paired 390 px phone page over the LAN listener; text box gets its own row on phones. Real microphone and phones in `docs/needs-donn.md`. `docs/decisions/2026-11-14-voice-input-ui.md`._
- [x] B6. Test: 20 recorded emergency questions (own recordings or public domain), word error rate per model, latency on the baseline.
  _`evals/voice/`: 20 questions as our own synthetic speech (macOS `say`, eight English voices), WAV and M4A; `bench.py` engine and app modes; results in `evals/voice/results/` and `docs/eval-results.md` "Voice input test". base.en 4.0% WER (3 of 20 questions with an error), small.en 3.0%; through the whole app 4.0% (WAV) and 5.0% (M4A), 0.2 to 0.4 s warm on Metal, cold start 4.7 to 8.6 s; slowest stand-in for the baseline (x86 under Rosetta, 4 threads) 0.78 s for base.en, 2.47 s for small.en. Real 8 GB laptop, real voices and phones still owed (`docs/needs-donn.md`)._

## Workstream C: Phone access over Wi-Fi

Depends on: nothing. Branch: `worktree-agent-acd00f2837b19576e`

- [x] C1. Decision record: exception to loopback only. Opt-in setting, off by default, off again at every launch unless the user turns it on that session (decide and record). Binds the LAN interface on a separate port; the loopback app stays as is.
  _`docs/decisions/2026-11-14-phone-access-lan-exception.md`: off at every launch, never saved; second in-process listener on one private IPv4, port 47474 or random; plain HTTP stated in the UI._
- [x] C2. Pairing: the laptop shows a QR code and a 6-digit code; the phone opens the URL, enters the code, gets its own device token (cookie). Codes expire in 5 minutes; rate limit wrong codes; the laptop lists paired devices and can revoke them. Origin and CSRF checks extend to the LAN origin.
  _`crates/server/src/lan.rs`, `lan_api.rs`, LAN guard in `auth.rs`; 6-digit code in the QR fragment, 5 min, single use, dies after 5 wrong tries, 10 tries a minute overall; SHA-256-hashed device tokens in `data/devices.json`; revoke cuts open responses; tests in `crates/server/tests/lan.rs`. Decision `2026-11-14-phone-pairing-and-device-tokens.md`._
- [x] C3. Limits on LAN clients: no `/api/quit`, no settings that change the engine or LAN mode, no model switching. Document the permission split in `docs/api.md`.
  _Default-deny allow list `auth::lan_allowed` (`403 computer_only`); phones get chats, library, maps, documents, pins, read-only settings; per-phone heartbeat deadlines. Table in `docs/api.md` "Phone access"; decision `2026-11-14-lan-allow-list.md`._
- [x] C4. UI: settings panel to turn on LAN mode, QR code (generated locally, no network), paired devices list, a banner on the laptop while LAN mode is on.
  _`ui/src/components/PhoneAccess.svelte` (toggle, address pick, QR + code with countdown, devices with Remove), `PairPage.svelte` (code from the QR fragment), banner in `App.svelte`; phones hide Quit, model switcher and settings. QR is SVG from the `qrcode` crate (decision `2026-11-14-pairing-qr-code-rust-svg.md`). Checked in headless Chrome against 192.168.40.137:47474._
- [x] C5. PWA: web app manifest and icons so the phone can add it to the home screen. No service worker caching of chats.
  _`ui/public/manifest.webmanifest`, `icon.svg`, `icon-192.png`, `icon-512.png` (also maskable), `apple-touch-icon.png`; links in `ui/index.html`; no service worker. Test `home_screen_manifest_loads_before_pairing`. Decision `2026-11-14-phone-home-screen-no-service-worker.md` (iOS home screen app may need a second pairing; Android makes a shortcut over HTTP)._
- [x] C6. Firewall notes per OS in `packaging/README.txt` (Windows and macOS will prompt).
  _New section "Using Prep Stick on a phone" in `packaging/README.txt`: Windows alert (Private only, Public network profile), macOS incoming-connections prompt and how to undo Deny, Linux ufw/firewalld for port 47474, guest Wi-Fi isolation._
- [x] C7. Tests: pairing flow, expired code, revoked device, LAN client blocked from admin routes, loopback unaffected. Manual test on a real phone added to `docs/needs-donn.md`.
  _`crates/server/tests/lan.rs` (14 tests, one ignored manual hold on the real address): pairing, wrong and expired codes, rate limit, Host/Origin/CSRF, revoke incl. a live answer stream cut, admin routes blocked, loopback unaffected, phone heartbeats, manifest. Real LAN checked on this Mac (192.168.40.137:47474) with curl and headless Chrome. Real-phone steps in `docs/needs-donn.md`._

## Workstream D: Original pages with pictures

Depends on: nothing. Branch: `worktree-agent-ad5c2ff04a86e6029`

- [x] D1. Decision record: how to keep originals. Default: ship source PDFs as files in each pack (`library/packs/<pack>/originals/`), record the page number for each passage at build time, and open them in the browser's built-in PDF viewer at `#page=N` (served by our server, no network). For HTML sources (CDC, Ready.gov), keep the images referenced by the page and show them inline in the reader.
  _`docs/decisions/2026-11-14-library-originals-and-images.md`: PDFs in `originals/` with a page per passage, opened at `#page=N` through a redirect route; filtered same-host images for HTML pages in `images/`; schema v3; vectors reused by exact text match._
- [x] D2. `library-build`: carry page numbers per passage for PDF sources (schema change: bump schema version with a migration path); copy originals; keep HTML images, rewrite their URLs to local paths. Record the added pack size.
  _Schema v3 (`articles.original`, `passages.page`, `passage_images`; v1 and v2 still read, documents index migrated, newer refused). `library-build` writes page markers, cuts ATP 3-50.21 Chapter 2 from its PDF with qpdf, keeps filtered same-host pictures (`--no-images` to skip), and `embed --reuse` copies unchanged vectors. Added pack size 200.6 MB (PDFs 53.3 MB, 626 pictures 147.1 MB); see `docs/library-sources.md`._
- [x] D3. Server: serve originals and images with range requests, path checks, correct content types.
  _`crates/server/src/originals.rs`: `GET /library/files/<pack>/{originals,images}/<file>` with ranges, ETag, fixed content types, pack and path checks, no symlinks; `GET /library/original/<id>?p=` redirects to the PDF at `#page=N`. Tests in `crates/server/tests/originals.rs`; `docs/api.md` "Library originals"._
- [x] D4. UI: "View original page" in the reader and in source citations; images inline for HTML sources with alt text.
  _Reader and chat panel show pictures inline (`PassageBody.svelte`, `lib/originals.ts`) and "View original page" (toolbar, per-page links, header); chat sources link to the PDF page. Checked in headless Chrome: Ready.gov water pictures load under the app CSP; USDA Guide 4 part 6 opens page 8 and an ATP 4-02.11 hypothermia source opens page 104, both the cited text._
- [x] D5. Rebuild the Essentials pack and vectors; check licenses for every shipped original (public domain or CC; note any exception).
  _Essentials rebuilt as `essentials-2026-11-14` (65,799 articles, 474,611 passages; with MedlinePlus 479,351) and installed in `dev-stick/library`; vectors reused for 478,776 passages, 575 embedded (9 s); danger list 36 of 36 still match. Licenses checked: 11 PDFs (HQDA x2 approved for public release, FEMA, USDA x8) and 626 pictures (CDC 481, Ready.gov 125, EPA 19, NHLBI 1), all US federal; exception for review: possible unmarked stock photos and one product photo on a CDC page (`docs/library-sources.md`). Old index, vectors, LICENSES.md, and essentials-2026-11-05 kept in `dev-stick/backups/library-2026-11-05/`._

## Workstream E: Map ruler and "ask about this spot"

Depends on: nothing. Branch: `worktree-agent-a15e1b22f95448194`

- [x] E1. Ruler: click points to measure straight-line distance (miles and km), clear, works on touch.
  _"Measure" button: tap or click points, running total in mi and km on each point, Undo, Clear, Done; checked with mouse and touch in headless Chrome. `ui/src/lib/measure.ts`, commit 20fe3b4._
- [x] E2. "Ask about this spot": long press or right click on the map opens a menu; "Ask about this spot" starts a chat with the coordinates, nearest place names from the gazetteer, elevation from the Terrain-RGB tiles, and any overlay hits (flood zone, shelter, hospital) as context. The model answers only from that context and the library.
  _Right click or 550 ms long press opens a menu. Facts: elevation (Terrain-RGB), FEMA flood zone point-in-polygon, named areas, POIs at the point, and `GET /api/maps/spot` (nearest places and safety places with direction). Sent as the first chat message so the user sees the context; the map prompt limits the answer to it and the library. Commit 09470d6._
- [x] E3. Tests and `docs/maps.md` update.
  _Rust: `Maps::spot`, gazetteer `nearest`, compass, `/api/maps/spot` (incl. 400s, phone read access). UI: `measure.test.ts`, `spot.test.ts`, ruler and route layers in the style test. `docs/maps.md` and `docs/api.md` updated._

## Workstream F: Offline directions

Depends on: E (shares the map page). Branch: `worktree-agent-a15e1b22f95448194`

- [x] F1. Decision record: routing engine. Default: build a road graph from the same OSM extract in `map-build` and route in Rust with contraction hierarchies (`fast_paths`, MIT or Apache 2.0); no JVM. Profiles: car and foot. Record graph size per region and query time.
  _`docs/decisions/2026-11-14-directions-road-graph-and-ch.md`: fast_paths + postcard + gzip, in-process. Buncombe 7.3 MB, query p95 under 0.7 ms; all of NC 219 MB, p95 under 3.2 ms, loads in 8.7 s. Commit 714df7a._
- [x] F2. `map-build`: extract the road graph (nodes, edges, speeds, names, turn restrictions where cheap), write a compact file per region pack.
  _Step `roads`: osmium OPL with locations, split at junctions, car and foot hierarchies, `roads-<region>.bin`. Turn restrictions not cheap with a node-based CH: left out and recorded. Commit 09b4610._
- [x] F3. Server: `GET /api/route?from&to&profile` returns the line, distance, time, and turn-by-turn steps with street names.
  _Path is `GET /api/maps/route` (next to the other map routes, readable by paired phones). Graph loads on first use; 404 `no_roads`, 422 `no_route`. Commit a94aa9d._
- [x] F4. UI: pick start and end (tap, search, "I'm here" pin), draw the route, list the steps, step through them. A notice that roads may be closed or damaged after a disaster and directions do not know it.
  _Directions panel with the notice always shown; From/To by search, "I'm here", or Pick on map; right click or long press "Directions from/to here"; Car or Walk; route line, Previous/Next step. Checked in headless Chrome. Commit 7cd447c._
- [x] F5. Chat tool `get_directions` so "how do I get to the nearest hospital" can answer with a route.
  _Routes to the quickest of the 3 nearest matches from "I'm here" or a named start; asks for a start when none. Answer links "Show the route to X on the map". Qwen3.5 4B used it end to end (Mission Hospital, 1.9 mi, closure notice repeated). Commits a94aa9d (tool), ba3ecb7 (link)._
- [x] F6. No live GPS (no secure context on a phone over Wi-Fi). Record this; revisit if a native app is chosen.
  _`docs/decisions/2026-11-14-directions-no-live-gps.md`. Commit e95af4f._
- [x] F7. Tests on the Asheville region; sizes for the Southeast estimate.
  _Unit tests on a synthetic town (one-way, footpaths, snapping, steps), server and chat tests, UI tests, and ignored real-data tests (`asheville_routes`, `bench_real_graph`). Southeast road graphs: 1.4 to 2.0 GB, one file per state. `docs/maps.md` updated._

## Workstream G: Encrypted chats and notes

Depends on: nothing. Branch: `worktree-agent-af9a8b52acbff7577`

- [x] G1. Decision record: encryption design. Default: optional passphrase lock; Argon2id key derivation; XChaCha20-Poly1305 or AES-256-GCM from RustCrypto (pure Rust, not a TLS crate; check `cargo deny`); encrypt message content, chat titles, notes and pins at the field level so SQLite WAL and small writes still work. No recovery: a lost passphrase loses the data, said plainly in the UI. Uploaded documents: decide whether they are covered (their search index holds plain text).
  _`docs/decisions/2026-11-14-encrypted-chats-and-notes.md`: Argon2id 128 MiB, 3 passes, 1 lane (140 ms on an M3 Max, about 0.5 to 1 s expected on the baseline); XChaCha20-Poly1305 per field with row-bound associated data; random data key wrapped by the passphrase key (the wrapped key is the check value); chat titles, message text, sources, places, notes and the whole pins file sealed; uploaded documents not covered, said in the UI._
- [x] G2. Notes: a simple notes page (create, edit, delete, search titles), stored on the stick.
  _`notes` table (migration 4) in `data/prepstick.sqlite`, `crates/server/src/notes.rs` (`/api/notes`, phones allowed), `ui/src/pages/NotesPage.svelte` (`#/notes/<id>`, list plus editor, saves 1.2 s after typing stops, one pane on phones); tests `notes_crud_search_and_limits`, `db::tests::notes_crud_and_title_search`; checked in Chrome on a temp stick._
- [x] G3. Lock flow: set, change, remove passphrase; unlock screen at start; auto-lock after idle; migrate existing plain data on first set.
  _`crates/server/src/vault.rs` (Argon2id, XChaCha20-Poly1305, zeroized keys), sealing in `db.rs` through a `Conn` wrapper (chat.rs only lost two log fields), `lock_api.rs` (`/api/lock*`, computer only; `423 locked` gate for chats, notes, pins on computer and phones; auto-lock 5/15/30/60/never, default 15, not while an answer is written), pins file sealed whole in `maps_api.rs`; UI `LockScreen.svelte`, `LockSettings.svelte` (what is and is not encrypted, no recovery), "Lock now" in the menu. Checked on a temp stick with the real 4B engine: set in Chrome, sqlite3 and grep found no message, title, note or pin text in the db, WAL, pins file or logs; restart started locked, wrong passphrase refused, unlock showed everything, a new answer was sealed, auto-lock fired after 5 idle minutes and the page showed the lock screen; change and remove in Settings worked (old passphrase refused, plain text back on disk after remove)._
- [x] G4. Tests: wrong passphrase, migration, change passphrase, data unreadable on disk without the key.
  _`crates/server/tests/lock.rs` (6 tests: plain data sealed on first set and unreadable with a separate SQLite connection and raw byte search, restart locked plus 423s and wrong passphrases, change keeps data and kills the old passphrase, remove stores plain text, auto-lock and settings, short passphrase), `lan.rs` `a_locked_stick_refuses_phones_and_only_the_computer_unlocks`, `vault` unit tests (tamper, moved field, rewrap)._

## Workstream H: Full Wikipedia pack

Depends on: nothing (long-running build; run at low priority). Branch: `worktree-agent-a6bfce52cd2b45751`

- [x] H1. Download the Kiwix English Wikipedia ZIM (top articles or nopic), record version, size, SHA-256, license (CC BY-SA 4.0).
  _`wikipedia_en_top1m_nopic_2026-04.zim` (1 M most read articles, full text, 17,134,155,148 bytes, SHA-256 f0ad000b...082662 checked), pack `wikipedia-full`, WikiMed articles skipped; `docs/decisions/2026-11-14-wikipedia-full-zim-choice.md`, notice and license text in `packaging/licenses/Wikipedia-CC-BY-SA-4.0.txt`._
- [x] H2. Build the Full pack with `library-build` (command in `docs/library-sources.md`); record article count, text size, index size, build time.
  _971,778 articles (11.7 GB markdown, 11,164,054 passages, 11.24 GB passage text); fetch 25.5 min with 6 ZIM readers, build 26 min, 1.0 GB RAM; index with Essentials + MedlinePlus 22.87 GB, `LICENSES-wikipedia-full.md` 255 MB. Streaming build, `--no-article-copies`, separate license list (`2026-11-14-library-large-pack-build.md`); keyword search leaves words in over 1% of passages out of the candidate search on indexes over 2 M passages (`2026-11-14-library-search-large-index.md`). Staged in `dev-stick/library-full-new`._
- [x] H3. Vectors for the Full pack: measure time and size; if too large, decision record on keyword-only for the Full pack or a smaller vector set (for example lead sections only).
  _Every passage: 11,164,054 vectors, 4.38 GB, 15 to 23 h (137/s measured on a 20k sample), both over the limits. Chose lead passage per article (`embed --lead-only-pack wikipedia-full`, first mostly-prose passage of the first 3): 971,778 embedded in 5,464 s, `vectors.bin` 1,451,129 vectors, 568.8 MB. Hybrid tuning hit@5 0.857 (Essentials alone 0.943), keyword only 0.743. `2026-11-14-wikipedia-full-lead-vectors.md`._
- [x] H4. Check search speed with both packs on the baseline; stick space budget with models, maps and Full pack on 64 GB.
  _M3 Max under load (baseline laptop not available, step in `docs/needs-donn.md`): keyword p50/p90 141/256 ms, hybrid 163/269 ms with Essentials + Full (Essentials alone 106/189 and 119/205; every word searched was 6.1/13.7 s). Capped word counts and no count for a prefix of a common word. Budget: about 40.1 GB of 64 GB with the Full pack (+22.6 GB), 23.9 GB left; tables in `docs/library-sources.md`. Full library installed in `dev-stick/library`; Essentials-only library kept in `dev-stick/backups/library-2026-11-14-essentials/`._
- [x] H5. `make-stick.sh --include-pack wikipedia-full`.
  _Left off by default; `--include-pack wikipedia-full` rebuilds the index (20 min), embeds with `--lead-only-pack wikipedia-full` reusing vectors, checks `LICENSES-wikipedia-full.md` and `licenses/Wikipedia-CC-BY-SA-4.0.txt`; sticks get no `packs/*/*.md` (saves 0.64 GB on Essentials too); warning over 56 GiB. Test image: `library/` 23.9 GB in 22 min. `docs/release.md`._

## Final

- [x] Z1. Verifier agent reviews every workstream against this plan, end to end with the real app; fix findings.
  _Verifier findings fixed on branch `worktree-agent-ae6a6ef0d8362414c` (commits `cb12433` to `4562ec4`), each with a test and a decision record: every `/api/*` response `Cache-Control: no-store`, chat photos included (`2026-11-14-api-no-store.md`); photo decode capped at 40 MP from the header, 192 MB decoder cap, one decode at a time (bomb.py: refused bombs add no RSS; 16 photos of 39.7 MP at once peak 886 MB, was 2.1 GB; `2026-11-14-photo-decode-limits.md`); the self-check judge sees map tool results, a route always keeps its closed-roads notice, "I'm here" is the start (4B 16/16 and 9B 14/16 answers with the route from the spot, all verified on the first attempt; was 3 attempts and no route; `2026-11-14-directions-self-check.md`); common-word searches with the Full pack 0.16 s at most (`q=the` was 3.8 s; `2026-11-14-library-search-common-words-only.md`); Full Wikipedia ranks below the emergency packs (tuning hit@5 0.857 to 0.914, paraphrase 0.500 to 0.542, equal to Essentials + MedlinePlus alone; `2026-11-14-reference-pack-weight.md`; the 0.943 baseline corrected to 0.914 in `2026-11-14-retrieval-baseline-correction.md`); CI shellchecks `fetch-speech.sh`; lock copy lists photos and warns about text saved before the lock; spot outside the map region; map-build drops tobacco and vape shops tagged as pharmacies (dev-stick gazetteer needs a rebuild, `docs/needs-donn.md`); transcribe decodes one at a time with a sample cap (`2026-11-14-z1-small-limits.md`); a refused photo message keeps no photos. Still open: 9B sometimes answers a directions question without calling a map tool (2 of 16 runs)._
- [x] Z2. Update `AGENTS.md` tech stack, `docs/api.md`, `docs/needs-donn.md` (real phone test, vision eval sign-off, new licenses for legal review).
  _`AGENTS.md`: vision projector, speech sidecar, embedding sidecar, routing, phone access rows, new crates and tools, the LAN exception and the no-store rule. `docs/api.md` updated with each Z1 fix. `docs/needs-donn.md`: photo input sign-off (three options), Argon2 unlock time on the baseline (log line to read), RAM on the 8 GB baseline with projector and speech loaded (verifier: about 5.8 GB with the 4B on the M3 Max), map rebuild for the pharmacy fix, new licenses (whisper.cpp, Whisper base.en, bge-small, projectors, OSM road graph) for legal review; the real phone test was already there (Workstream C)._
- [ ] Z3. All gates pass on `build/v1-foundation`; push (once a remote exists).

## Log

| Date | Item | Commit | Note |
|---|---|---|---|
| 2026-11-14 | plan | `9e4c19c` | created |
| 2026-11-14 | C (phone access) | `d733c25` to `666a547` | landed on `build/v1-foundation` directly (no merge commit); reached the E and F branch through `ae839c6` |
| 2026-11-14 | D (originals and pictures) | `c4d75d5` (merge build into D), `89dbcd9` to `6bef676` | fast-forwarded into `build/v1-foundation`; reached the E and F branch through `ae839c6` |
| 2026-11-14 | G (encrypted chats and notes) | `1b19f6e` | merge of `worktree-agent-af9a8b52acbff7577` (`67c4fc7` to `157b9c2`) |
| 2026-11-14 | A (vision) | `4fcd5f4`, `f9aa8f6` (merges of build into A), `a9c8c56` to `33083d4` | fast-forwarded into `build/v1-foundation`; reached the E and F branch through `efb0a38` |
| 2026-11-14 | E (ruler, ask about this spot) and F (directions) | `20fe3b4` to `466ec13` | branch `worktree-agent-a15e1b22f95448194` (merged build in `ae839c6`, `efb0a38`), fast-forwarded into `build/v1-foundation` |
| 2026-11-14 | B (voice input) | `a19f6c1` | merge of `worktree-agent-aad3a2574b771b881` (`d93bcb9` to `104ce45`) |
| 2026-11-14 | A (photo safety fix 1) | `26b4a5a` | merge of `worktree-agent-a8256d44de88fc777` (`ae0cfa6` to `80131d7`); then `1697b65` grades, `051a3b2` vision gate |
| 2026-11-14 | H (Full Wikipedia pack) | `4b473cb` | merge of `worktree-agent-a6bfce52cd2b45751` (`aba854e` to `5583bfa`) |
| 2026-11-14 | Z1 fixes, Z2 docs | `cb12433` to this commit | branch `worktree-agent-ae6a6ef0d8362414c`, not merged yet |
