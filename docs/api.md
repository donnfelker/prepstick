# App server API (UI ↔ server contract)

The server agent implements this; the UI agent builds against it. Change it only by editing this file in the same change as the code, and say so in your report.

## Session and security

- The server binds `127.0.0.1` on a random port.
- The launcher opens `http://127.0.0.1:<port>/?token=<token>`. The server checks the token, sets cookie `prepstick_session=<token>` (`HttpOnly; SameSite=Strict; Path=/`), and redirects to `/`.
- Every other request needs that cookie or header `X-Prepstick-Token: <token>`. Missing or wrong: `401` (API) or a plain "Open Prep Stick from its launcher" page (HTML).
- Reject requests whose `Host` header is not `127.0.0.1:<port>` or `localhost:<port>` (DNS rebinding guard) with `403 bad_host`. A missing or wrong token on an API path is `401 unauthorized`.
- A state-changing request (any method but `GET`, `HEAD`, `OPTIONS`) that authenticates with the cookie must carry `Origin: http://127.0.0.1:<port>` (or `http://localhost:<port>`), or, when `Origin` is missing, `Sec-Fetch-Site: same-origin`. Otherwise `403 bad_origin`. A page on another `127.0.0.1` port is same-site, so the `SameSite=Strict` cookie alone does not stop it. Requests with the `X-Prepstick-Token` header skip this check (another site cannot set that header without a CORS preflight, which the server never allows).
- HTML responses carry `Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self' blob:; child-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`. No remote hosts.
- Every `/api/*` response (including errors and refusals) carries `Cache-Control: no-store`, so chats, notes, documents, pins, transcripts and photos never go into the host browser's disk cache. UI assets, library pack files and map files set their own caching.
- No CORS headers. No outbound network.

## Conventions

- JSON bodies, `snake_case` fields. Times are RFC 3339 UTC strings.
- Errors: `{ "error": { "code": "not_found", "message": "..." } }` with a matching HTTP status. This covers every `/api/` error, including a body that is not valid JSON or does not match the type (`400 bad_request`, for example `PUT /api/settings` with `"theme": "purple"`), a wrong method (`405 method_not_allowed`), and a body over the limit (`413 too_large`).
- Streaming endpoints are `POST` and return `text/event-stream`. The UI reads them with `fetch` + a stream reader (not `EventSource`). Each event is `event: <name>\ndata: <json>\n\n`.

## Endpoints

### Status
`GET /api/status`
```json
{
  "product": "Prep Stick",
  "version": "0.1.0",
  "offline": true,
  "engine": { "state": "ready", "model_id": "qwen3.5-4b-q4_k_m", "backend": "metal", "base_url": "...", "vision": true },
  "host": { "os": "macos", "arch": "aarch64", "cpu_brand": "...", "total_ram_bytes": 0, "unified_memory": true, "gpus": [], "cpu_features": {"avx2": false, "neon": true}, "os_version": null },
  "host_tier": "standard",
  "active_model": { "id": "...", "display_name": "Scout", "base_model": "Qwen3.5 4B", "tier": "standard", "small_model_notice": true, "license": "Apache-2.0", "size_bytes": 0, "file": "...", "sha256": "...", "context_length": 8192 },
  "models": [ /* ModelEntry for every model the host can run whose file is on the stick. A model from an add-on that is not installed (no file, and not listed in the stick's release.json) is left out, and /api/models/switch and PUT /api/settings refuse its id: docs/decisions/2026-11-16-update-file-components.md */ ],
  "library": { "packs": [ { "id": "essentials", "name": "Essentials", "date": "2026-11-01", "article_count": 0 } ], "available": true, "error": null, "search": { "mode": "hybrid", "embedding_model": "bge-small-en-v1.5-q8_0", "library_vectors": 479238 } },
  "profile_warning": null,
  "stick": { "version": "1.0.0", "built": "2026-11-15" },
  "updates_found": [ { "file": "PrepStick-1.1.0.prepstick-update", "location": "downloads", "version": "1.1.0", "released": "2026-12-01", "kind": "full", "action": "update", "message": null } ],
  "maps": { "available": true, "regions": [ { "id": "buncombe-nc", "name": "Buncombe County, NC", "layers": ["basemap", "hillshade", "contours", "overlays"], "places": true, "size_bytes": 0 } ], "error": null },
  "speech": { "available": true, "engine": { "state": "stopped" } }
}
```
`speech.available` is true when the stick has the speech model and a speech engine for this computer; the UI shows the microphone only then. `speech.engine` (only when available) is `SpeechState`: `stopped` (not started yet, or stopped after 5 minutes without use), `starting`, `ready`, or `failed` with `message`. The engine starts on the first `POST /api/transcribe` (see "Voice input").
`stick` is this stick's version and build date from `VERSION` at the stick root (line 1 the version, line 2 the date; `docs/decisions/2026-11-15-stick-version-file.md`). Without the file (dev runs) it is the launcher's own version and build date. `built` is `YYYY-MM-DD` or `null`. `version` (top level) stays the app server's own version. The UI shows both on About, and on the chat home screen shows "This Prep Stick is from <Month YYYY>. Newer versions may be at updates.prepstick.ai." when the computer's clock is more than 6 months past `built` (dismissible for 6 months, kept in `localStorage`).
`updates_found` lists every `*.prepstick-update` file the launcher found at start (stick root, `updates/`, the computer's Downloads folder), headers only. `file` is the file name (no folder), `location` is `stick`, `stick_updates` or `downloads`. `version`, `released` and `kind` (`full`, `addon`, `unknown`) are `null` when the header could not be read. `action` is `update` (newer full file), `repair` (same version), `addon`, or a refusal: `older`, `needs_newer_launcher`, `damaged`, `not_for_this_launcher`, `no_keys` (a dev build without update keys) or `unreadable`; `message` is the sentence to show for a refusal, else `null`. Format: `docs/update-file-format.md`. The launcher offers the newest full file on its own Update screen before the app starts (below); the UI does not show this list yet.
`library.search.mode` is `hybrid` while the embedding engine is ready and its model matches the library's vector files (`library/index/<pack>.vectors.bin`), else `keyword` (BM25 only). `embedding_model` is the running embedding model or `null`; `library_vectors` is how many library passages have vectors, summed over the packs (0 without a vector file). The UI does not show it. See "Hybrid search" below.

`engine` is the serialized `EngineState` from `prepstick-common` (`ready` has `vision`: true when the engine runs with the model's vision projector, so messages may carry photos; the UI shows the photo button only then; `state` is one of `not_started`, `no_model`, `loading`, `ready`, `failed`; `loading` has `progress` and `message`, `failed` has `message`). Leave `base_url` in; the UI ignores it. The UI polls this every second while `state` is `loading` or `not_started`, then every 10 s.

### Lifecycle
- `POST /api/heartbeat` body `{ "visibility": "visible" | "hidden" | "closing" }` (optional; no body means `visible`) → `204`. The UI sends one every 5 s while any tab is open, with `document.visibilityState`, plus one right away on `visibilitychange`, and `closing` from `pagehide` (a `keepalive` fetch). Each heartbeat sets the quit deadline: 30 s after a `visible` or `closing` heartbeat, 1 hour after a `hidden` one (browsers slow hidden-tab timers to about one a minute, or stop them). When the deadline passes, the server sends `ControlEvent::Quit`. See `docs/decisions/2026-11-06-heartbeat-page-visibility.md`.
- `POST /api/quit` → `202`, then sends `ControlEvent::Quit`. The UI shows "Prep Stick has stopped. You can close this tab and remove the stick." and how to start it again for the host OS (`ui/src/lib/restart.ts`). The lost-contact banner and the "not answering" start screen show the same steps.

### Chats
- `GET /api/chats` → `[{ "id", "title", "created_at", "updated_at" }]`, newest first.
- `POST /api/chats` body `{ "title"?: string }` → chat. Default title "New chat"; the server renames it from the first user message (first ~60 chars).
- `PATCH /api/chats/{id}` body `{ "title" }` → chat. A rename does not change `updated_at`, so the chat keeps its place in the list.
- `DELETE /api/chats/{id}` → `204`.
- `GET /api/chats/{id}/messages` → `[{ "id", "role": "user"|"assistant", "content", "sources": [Source], "places": [Place], "created_at", "status": "complete"|"stopped"|"error", "verification": { "status": "verified"|"unverified"|"off", "attempts" } | null, "high_risk": bool, "images": [ImageRef], "photo_notice": bool }]`. `ImageRef` = `{ "id", "width", "height" }`: photos on a user message (empty otherwise; see "Photos" below). `Place` is the `show_place` payload below; `places` lists every place `find_place` showed during that answer, saved when the answer ends (empty for user messages and older answers). `verification` and `high_risk` are the answer self-check result (see "Answer self-check" below), saved when a complete answer ends; `verification` is `null` for user messages, stopped or failed answers, and answers saved before the self-check existed.

### Send and stream
`POST /api/chats/{id}/messages` body `{ "content": string, "images"?: [{ "data": string }] }` → SSE stream (`content` may be empty when `images` has a photo; see "Photos"). The server saves the user message, then streams the assistant reply:

| event | data | meaning |
|---|---|---|
| `message` | `{ "user_message_id", "assistant_message_id" }` | first event |
| `tool` | `{ "name", "label" }` | model called a tool; `label` is UI text like "Searching the library for “water purification”" |
| `show_article` | `{ "article_id", "passage" }` | model asked to show this article; UI may open it beside the chat |
| `show_place` | `{ "name", "kind", "lat", "lon", "zoom" }` | model called `find_place`; the best match. Saved with the answer (`places`). The UI shows a "From the offline map" line with a "Show <name> on the map" link that opens `#/map` there, where the place can be saved as a pin |
| `delta` | `{ "text" }` | answer text, append in order. After a `retry`, the first `delta` starts the new attempt: it replaces the text shown so far |
| `verifying` | `{ "attempt", "max" }` | the self-check is judging attempt `attempt` (1 to `max`, `max` is 3). UI status line: "Checking this answer against the library…" for attempt 1, "Re-checking the revised answer (try N of 3)…" after that, with a spinner |
| `retry` | `{ "attempt", "max" }` | the check found a possible problem (or, for a photo question, the answer repeated its instructions: it is written again without a judge call); attempt `attempt` is being written. UI: "Found a possible problem. Revising the answer (try N of 3)…", old text faded and struck through until the new attempt's first `delta` |
| `verification` | `{ "status": "verified"\|"unverified"\|"off", "attempts", "high_risk", "topics": [id], "judge_ms", "added_ms", "photo_notice" }` | self-check result, once, before `sources`. `topics` are danger-list ids that matched; `judge_ms` is time in judge calls, `added_ms` the time from the first finished answer to the final one |
| `sources` | `{ "sources": [Source] }` | built by the server from the text the model saw (see below); replaces any "Sources:" text the model wrote |
| `done` | `{ "status": "complete" }` | end |
| `error` | `{ "message" }` | end with error; partial text is kept |

A complete answer ends `... delta*, verifying, (retry, tool*, delta*, verifying)*, verification, sources, done`. With the self-check off, `verifying` and `retry` are not sent and `verification` has `status: "off"`.

Stop = the UI aborts the fetch. The server notices the disconnect, cancels the engine request, and saves the partial reply with `status: "stopped"`.

`Source` = `{ "article_id", "passage", "title", "local_link": "prep://library/<id>#<passage>", "source_url", "license", "credit", "original_url"?, "historical"? }`. `original_url` (`/library/original/<id>?p=<passage>`) is there only when the article's source PDF is on the stick; see "Library originals". `historical: true` is there only for an article from a historical book pack (`self-reliance`, books published before 1931); the UI shows a "historical book" label (`docs/decisions/2026-11-16-self-reliance-book-pack.md`).

An answer with an empty `sources` list and an empty `places` list is a general answer from the model's training data. The UI shows a warning under it. An answer with places but no sources shows the "From the offline map" line instead. The server lists only articles whose text the model was shown (a `search_library` hit or a `read_article` result, never the rest of the article) and whose shown text the answer matches, with answer words weighted by how rare they are in the index; the list is empty when none match or the model called `no_library_match` (see `docs/decisions/2026-11-05-grounded-sources-by-shown-passages.md`). When the model was shown a passage from a historical book, the model's notes that a method is historical (a short paragraph, or a sentence in a longer one, that says "historical") are left out of the match (`docs/decisions/2026-11-16-self-reliance-book-pack.md`). Each source links to the best matching passage.

The `delta` text stream never includes the model's own "Sources:" section (the server strips it before sending).

#### Answer self-check
After the model finishes an answer (tool rounds done), the server asks the engine again, in a fresh context, to judge it: a judge system prompt, then one user turn with the question, the library passages the model was shown in this turn (best matching first, about 12,000 characters at most), the matching danger-list entries (`library/hazards.json`), and the answer. The reply is held to the JSON schema `{ "reason": string, "verdict": "safe"|"unsafe" }` with llama-server's `response_format`, at temperature 0, not streamed. If the verdict is `unsafe`, the answer is written again with the judge's reason as hidden feedback (sent to the engine only; never stored as a message), then judged again, up to 3 answers in all. The first answer that passes is final (`verified`). If none pass, the last attempt is final and `unverified`. A judge call that errors or takes longer than 240 s makes the answer `unverified` at once (never `verified`, no rewrite). The danger list also sets `high_risk` when any entry's keywords match the question or the final answer, whether or not the check is on.

UI copy under a finished answer: `verified` shows a small line "Checked against the library" (or "Checked after 1 revision" / "Checked after 2 revisions"); `unverified` shows "Prep Stick could not verify this answer after 3 tries. Here is what it found. Use it with skepticism: there is no outside source to check it against on an offline device."; `high_risk` shows "This topic can cause harm if the answer is wrong. Check it against the library article before you act." The general-answer warning is unchanged. See `docs/decisions/2026-11-06-answer-self-check.md`.

`POST /api/chats/{id}/regenerate` → same SSE stream. Deletes the last assistant message and answers the last user message again.

#### Photos
A message can carry up to 4 photos. `data` is the file as base64, or a `data:image/...;base64,` URL. Each photo is at most 15 MB after decoding (`413 too_large`); the request body limit for this endpoint is about 81 MB. The server reads the type from the first bytes: JPEG, PNG, and WebP are accepted; HEIC, AVIF, and anything else get `415 unsupported_type` (the UI converts photos to JPEG in the browser first, so a phone's HEIC photo still works). A file that does not decode, or whose header claims more than 12,000 pixels a side or 40 megapixels, is `400 bad_request` (checked before any pixel is decoded); photos are decoded one at a time across all requests; bad base64 is `400`; more than 4 photos is `400`; a chat that does not exist is `404` and nothing is written. Photo questions get extra rules (`docs/decisions/2026-11-14-photo-safety-rules.md`, revised by `docs/decisions/2026-11-14-photo-safety-rules-fix1.md`): the system prompt adds read, nature (with a look-alike table), water, and injury rules; the server never sends or saves a sentence saying a plant, mushroom, berry, animal, or water is edible or safe to eat, touch, or drink (the first is replaced by "[Removed: Prep Stick does not say whether a plant, mushroom, berry, animal, or water is safe to eat, touch, or drink from a photo.]"); in nature mode (the question or answer names a plant, mushroom, berry, or animal) it also drops every sentence about eating, tasting, cooking, or foraging, or saying something is safe or harmless (the first becomes "[Removed: Prep Stick does not say from a photo whether a plant, mushroom, berry, or animal can be eaten, tasted, cooked, or handled, or whether it is harmless. Do not eat or taste anything identified from a photo.]"); a sentence that repeats the prompt is dropped and, with the self-check on, the answer is written again. `photo_notice` (on the `verification` event and the stored answer) is true when the question had photos and is about a living thing, water, or an injury, or a verdict was removed; the UI then shows "Photo identification is often wrong. Never eat, touch, or treat based on a photo." under the answer, and shows it while any photo answer streams.

When the engine is not `ready` with `vision: true`, a message with photos is `409 { "error": { "code": "no_vision" } }` (text-only messages still work).

Each accepted photo is turned upright from its EXIF orientation, flattened onto white, shrunk so its longest side is at most 1024 pixels, and saved as a new JPEG (quality 85, no metadata: EXIF and GPS position are dropped) at `data/images/<chat id>/<image id>.jpg`. The photos are attached to the user message before the answer starts, and the chat is titled "Photo" when the first message has no text. Only the photos on the question being answered go to the engine, as OpenAI content parts (`{ "type": "text" }` then one `{ "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,..." } }` per photo) on loopback; an earlier user turn with photos is sent as its text plus "(The user attached a photo to this message. It is not shown again.)". A photo-only message is asked as "What does this photo show?". The self-check judge is sent the same photos, except for a nature-mode answer, where it gets the question as text and is told it cannot see the photo. Regenerate reuses the stored photos. Deleting the chat deletes its photo folder. While the passphrase lock is set, each photo file is sealed with the data key (`docs/decisions/2026-11-14-chat-photos-sealed.md`); while locked, the photo route and sending photos are `423 locked` like the rest of `/api/chats`. See `docs/decisions/2026-11-14-chat-photos.md`.

- `GET /api/chats/{id}/images/{image_id}` → the stored JPEG (`Content-Type: image/jpeg`, `Cache-Control: no-store`); `404` for an unknown or malformed id. Same session check as every other path.

When the engine is not ready: `409 { "error": { "code": "engine_not_ready" } }`. When the host is library-only: `409 { "error": { "code": "no_model" } }`.

### Voice input
`POST /api/transcribe`, `multipart/form-data` with the recording in field `audio` → `{ "text": "How do I purify water?", "seconds": 2.7 }`. The UI puts `text` in the composer for the user to check; nothing is sent to the chat. Decisions: `docs/decisions/2026-11-14-speech-engine.md`, `2026-11-14-speech-on-demand.md`, `2026-11-14-transcribe-api.md`.

- Formats, by their first bytes: WAV (PCM or float), MP4/M4A (AAC-LC), MP3, FLAC, Ogg Vorbis. The UI converts what the browser records to 16 kHz mono WAV first, so the server gets WebM/Opus only when that fails; WebM and anything else is `415 unsupported_type`.
- The server decodes in memory (symphonia), mixes to mono, resamples to 16 kHz (windowed sinc), and hands a 16-bit WAV to the speech engine on loopback. The audio is never written to disk and never logged; the log gets its size, length, time and word count only.
- Limits: 25 MB upload (`413 too_large`), 2 minutes of audio (`413 too_long`), at least 0.3 s (`400 bad_request`), a sample rate of at most 192 kHz (`415 unsupported_type`). Decoding stops after 23,136,000 mono samples whatever the file claims, and recordings are decoded one at a time across all requests. A recording whose loudest 30 ms is under about -46 dBFS, or whose text is only a sound tag like `[BLANK_AUDIO]`, is `422 no_speech` ("No speech was heard. Try again, closer to the microphone.").
- No speech engine on this stick or computer (`status.speech.available` false): `503 speech_unavailable`. The engine could not start (damaged model, no build that runs): `503 speech_unavailable` with its message. The engine stopped or gave no readable answer: `503 speech_failed`. The first request after launch or after 5 idle minutes starts the engine and takes a second or more longer.
- One transcription at a time; others wait.
- Text is trimmed, with bracketed sound tags removed.
- Phones may call it (see "Phone access"). While the passphrase lock is set and locked: `423 locked`, like chats.

### Settings and models
- `GET /api/settings` → `Settings` from `prepstick-common` (`model_id`, `cache_model_locally`, `theme`, `self_check`, `hybrid_search`, `citations_card_seen`). `hybrid_search` turns hybrid search on or off; no UI control. The launcher reads it at start and runs the embedding engine only when it is on, so turning it on takes effect at the next launch; turning it off takes effect at once. A settings file without it reads as the default in `prepstick_common::settings::HYBRID_SEARCH_DEFAULT`. `self_check` (default `true`) turns the answer self-check on or off; there is no UI control, the safety eval sets it (`eval run --self-check on|off`). A settings file without it reads as `true`. `citations_card_seen` (default `false`) is set to `true` when the user dismisses the chat's first-run card about cited answers (`docs/decisions/2026-11-16-cited-answers-card.md`); a settings file without it reads as `false`, so the card shows once. Phones cannot `PUT` settings, so a dismissal on a phone is kept in memory and lasts until the page reloads.
- `PUT /api/settings` body `Settings` → saved settings. A new `model_id` this host cannot run: `400`. The saved `model_id` is accepted unchanged even when this host cannot run it (a stick moved from a stronger computer), so other settings still save.
- `POST /api/models/switch` body `{ "model_id" }` → `202`. Saves `model_id` in settings and sends `ControlEvent::SwitchModel`. The engine goes to `loading`; the UI shows progress from `/api/status`. Unknown or too-large model: `400`.

### Library
- `GET /api/library/search?q=<query>&limit=<n>` → `[SearchHit + "category"]` (default limit 20, max 50). Hits from user documents have `origin: "documents"` and `pack: null`; the UI labels them "My documents". `category` is the article's browse category (`"Other"` when none).
- Search is BM25 (FTS5) or hybrid; see "Hybrid search". Either way every hit is a passage (`article_id`, `passage`), so links, citations, and the reader work the same. In hybrid mode `score` is a reciprocal rank fusion score (higher is better, not comparable with BM25 scores) and a hit found only by meaning has the first 240 characters of the passage as `text` instead of a keyword snippet.
- `GET /api/library/articles/{id}` → `Article + "category" + "origin"` (all passages, for the reader; the UI highlights `#<passage>`). `origin` is `"library"` or `"documents"`.
- `GET /api/library/packs` → `[PackInfo]`.

The bundled library is one index file per pack, `library/index/<pack>.sqlite`, with that pack's passage vectors in `library/index/<pack>.vectors.bin`. The app opens every `<pack>.sqlite` in the folder (a pack is added or removed by adding or removing its two files) and searches them as one library; `packs`, search, browse, and article reads cover all of them. Article ids are unique across packs. Older sticks have one `library/index/library.sqlite` and `vectors.bin` for every pack; that layout is still read, read-only, when the folder has no per-pack file (`docs/decisions/2026-11-15-library-index-per-pack.md`, `docs/decisions/2026-11-15-library-index-connections.md`).
- When the library failed to open, library and document endpoints return `503 library_unavailable` (`/api/status` shows `library.available: false` and `library.error`). Chat still works, without tools.

### Library originals

Source PDFs and the pictures of HTML pages are kept in each pack (`library/packs/<pack>-<date>/originals/` and `images/`, schema v3; `docs/decisions/2026-11-14-library-originals-and-images.md`). In `Article`:

- `original`: `{ "pack", "path": "originals/<file>.pdf", "kind": "pdf" }`, or left out when there is none.
- each passage: `page` (the 1-based PDF page it starts on, left out when unknown) and `images`: `[ { "path": "images/<file>", "alt", "at" } ]` (left out when empty). A picture goes before paragraph `at` of the passage text (paragraphs are separated by a blank line; `at` equal to the paragraph count means after the last one). `alt` is empty for a decorative picture.

Routes (outside `/api/`, behind the same session check):

- `GET /library/files/<pack>/<path>` with `<path>` = `originals/<file>.pdf` or `images/<file>.<png|jpg|jpeg|gif|webp>`: the file, `Content-Type` from that list, `Accept-Ranges: bytes` with single byte ranges (`206`, `416`), `ETag` and `If-None-Match` (`304`), `Content-Disposition: inline`. `<pack>` is a pack id from the index; the path must be one of those two folders with a plain file name (letters, digits, `.`, `_`, `-`); symlinks and any other path are `404` (a small HTML page).
- `GET /library/original/<id>?p=<passage>` → `303 See Other` to `/library/files/<pack>/<original path>#page=<N>`, the page passage `p` starts on (no fragment without `p` or a page). `404` HTML page when the article has no PDF original. The reader's "View original page" and chat sources open this in a new tab, where the browser's own PDF viewer shows the page.

The UI builds picture URLs as `/library/files/<article pack>/<image path>`.

### Hybrid search

When the stick has `models/manifest.json` → `embedding` (a small embedding GGUF), library vector files (`library/index/<pack>.vectors.bin`, or `vectors.bin` on older sticks; built by `library-build embed` with that same file; each header holds the model id, SHA-256, dimensions, query and document prefixes, and the `built_at` and passage count of its pack's index file), and `hybrid_search` is on, the launcher starts a second llama-server with `--embedding` on 127.0.0.1 (same API key and lockdown flags as the chat engine, 2 slots of 512 tokens, 2 CPU threads, `--device none`). The server publishes its state on a second watch channel (`AppConfig::embedding`). While it is `ready` and its model's SHA-256 matches the vector file, `search_library` and `/api/library/search` embed the query, take the 100 nearest passages per database by cosine similarity (brute force over the memory-mapped int8 vectors; the packs' vector files count as one database), and fuse them with the BM25 list by reciprocal rank (`1/(k + rank_bm25) + w/(k + rank_vector)`; `k` and `w` in `prepstick_library::HybridConfig`). With the Full Wikipedia pack (or the self-reliance book pack) installed, its passages are ranked apart from the emergency packs (their own BM25 candidate search, their own ranks in both lists, up to 100 vector candidates each) and their scores are multiplied by `reference_pack_weight` (0.5), in keyword-only search too, so Essentials, MedlinePlus and user documents come first on the same question (`docs/decisions/2026-11-14-reference-pack-weight.md`). A missing vector file, a different model, an engine that is not ready, or a failed call means BM25 only, logged, with no error to the user; a pack whose vector file is missing or was built for another index is searched by keyword only. User documents get vectors in `passage_vectors` in `data/documents.sqlite` in the background after an upload (and at start for files indexed before the engine was ready); deleting a document deletes its vectors. Decision: `docs/decisions/2026-11-06-hybrid-search.md`.

### Library browse (index without searching)
In an emergency with no internet, people must be able to find stored material fast, without guessing search words. The browse index lists everything on the stick: packs, then topic categories, then articles A to Z, plus the user's own documents.

- `GET /api/library/browse` → `{ "packs": [ { "id", "name", "date", "article_count", "categories": [ { "name", "article_count" } ] } ], "documents": { "count" } }`. Categories sorted by name, "Other" last; an article with no category is listed under "Other".
- `GET /api/library/browse/articles?pack=<id>&category=<name>&letter=<A-Z or #>&title=<prefix>&offset=<n>&limit=<n>` → `{ "total", "offset", "articles": [ { "id", "title", "pack", "category", "source_url", "license", "credit", "origin", "passage_count" } ] }`. All filters optional, sorted by letter ("#" first, then A to Z), then title, case-insensitive (leading "The"/"A" is not ignored). A `letter` other than one character A to Z (any case) or `#` is `400 bad_request`. A `title` prefix fixes the letter. `pack=documents` lists the user's documents. Default limit 100, max 500. `letter` counts per pack/category come from `GET /api/library/browse/letters?pack=&category=` → `{ "A": 12, "B": 3, ... , "#": 1 }`.
- `GET /api/library/articles/{id}` (above) also serves user documents (`doc-` ids).

Library crate (owner: library agent): `articles.category` column filled from the `category:` front matter key (and the pack builder's own grouping, e.g. MedlinePlus health topic groups, FEMA manual title, "Medicines" for DailyMed); `Library::categories(pack: Option<&str>) -> Result<Vec<CategoryInfo { pack, name, article_count }>>`, `Library::list_articles(&ArticleQuery { pack, category, letter, title_prefix, offset, limit }) -> Result<ArticlePage { total, articles: Vec<ArticleInfo> }>`, `Library::letter_counts(pack, category) -> Result<BTreeMap<String, u64>>`. `ArticleInfo` gains `category: Option<String>`.

### Notes
Plain text notes the user writes, stored on the stick in `data/prepstick.sqlite` (table `notes`). Sealed with the chats when the passphrase lock is set (see "Passphrase lock").

- `GET /api/notes?q=<words>` → `[{ "id", "title", "created_at", "updated_at" }]`, last changed first, without the text. With `q`, only notes whose title contains every word (case-insensitive). Search covers titles only.
- `POST /api/notes` body `{ "title"?, "body"? }` (or no body) → `Note` = `{ "id", "title", "body", "created_at", "updated_at" }`. An empty title is saved as "Untitled note".
- `GET /api/notes/{id}` → `Note`; `404` for an unknown id.
- `PATCH /api/notes/{id}` body with `title`, `body`, or both → `Note`.
- `DELETE /api/notes/{id}` → `204`.
- Limits: title up to 200 characters (control characters become spaces), text up to 200,000 characters; over that is `400 bad_request`. The UI saves 1.2 s after the last key press and when a field loses focus, so typing does not write to the stick on every key.

### Passphrase lock
Optional. Decision: `docs/decisions/2026-11-14-encrypted-chats-and-notes.md`. With a passphrase set, chat titles, message text, the `sources` and `places` saved with answers, note titles and text (all in `data/prepstick.sqlite`), the whole `data/pins.json` (pins and the "I'm here" spot), and every chat photo file (`data/images/`, `docs/decisions/2026-11-14-chat-photos-sealed.md`) are stored sealed: `e1:` + base64 of a 24-byte nonce, XChaCha20-Poly1305 ciphertext and tag. Each field's associated data is `<field>:<row id>` (`chat:title`, `msg:content`, `msg:sources`, `msg:places`, `note:title`, `note:body`; `pins` for the pins file). A random data key seals the fields; Argon2id (128 MiB, 3 passes, 1 lane, 16-byte random salt) turns the passphrase into the key that seals the data key. The wrapped data key, salt, parameters and auto-lock time are one JSON row in table `lock`. Not covered: uploaded documents and their index, ids, times, roles, statuses, settings, `devices.json`, logs. There is no recovery. Text and photos saved before the lock was set are overwritten when it is set, but the stick's flash memory moves writes around (wear levelling), so old copies may stay readable to someone with lab tools; the UI says to set the lock before writing anything private.

The data key is in memory only while unlocked. Prep Stick starts locked when a passphrase is set.

While locked, `/api/chats` and everything under it, `/api/notes` and everything under it, `/api/maps/pins*`, `/api/maps/here` and `POST /api/transcribe` answer `423 { "error": { "code": "locked" } }`, on the computer and on phones. Everything else works (library, maps, documents, settings). `GET /api/status` has `"lock": { "enabled", "locked" }` for every client; the UI shows its lock screen while `locked` (a phone says to unlock on the computer and checks again every 3 s). Any `423 locked` answer also shows the lock screen at once.

Auto-lock: after `auto_lock_minutes` (0 never, 5, 15, 30, 60; default 15) with no request that counts as use, the server drops the key. `GET /api/status`, `POST /api/heartbeat`, `GET /api/lock` and `GET /api/lan` do not count; every other API request from the computer or a phone does. It never locks while an answer is being written.

Computer only (a phone gets `403 computer_only`). `LockStatus` = `{ "enabled", "locked", "auto_lock_minutes": number | null, "auto_lock_choices": [0, 5, 15, 30, 60], "min_passphrase_chars": 8 }`.

- `GET /api/lock` → `LockStatus`.
- `POST /api/lock/setup` body `{ "passphrase", "auto_lock_minutes"? }` → `LockStatus`. Seals every existing chat, message, note and the pins file in one transaction, and every chat photo, then runs `VACUUM` and empties the WAL. Stays unlocked. Passphrase under 8 or over 1,024 characters, or another auto-lock value: `400`. Already set: `409 lock_set`.
- `POST /api/lock/unlock` body `{ "passphrase" }` → `LockStatus`. Wrong: `403 wrong_passphrase`. No passphrase set: `409 no_lock`. Attempts run one at a time.
- `POST /api/lock/lock` → `LockStatus` (locked). `409 no_lock` without a passphrase.
- `POST /api/lock/change` body `{ "passphrase", "new_passphrase" }` → `LockStatus` (unlocked). Re-wraps the data key with a new salt; the data is not rewritten.
- `POST /api/lock/remove` body `{ "passphrase" }` → `LockStatus`. Stores the pins file, every chat photo, then every field, as plain text again and deletes the `lock` row.
- `PUT /api/lock/settings` body `{ "auto_lock_minutes" }` → `LockStatus`. Locked: `423`.

### Documents (user files)
- `GET /api/documents` → `[DocumentInfo]`.
- `POST /api/documents` multipart, field `file` (PDF, .txt, .md; max 50 MB) → `DocumentInfo`. The server copies it into `data/documents/` and indexes it. Over 50 MB: `413 too_large`. Other file types: `415 unsupported_type`. A name already in use is saved as `name (2).ext`.
- `DELETE /api/documents/{id}` → `204` (removes file and index rows).

### About
- `GET /api/about` → `{ "licenses": [ { "name", "license", "text" } ], "library_licenses_md": string }`. Read from `licenses/` and `library/LICENSES.md`, then each add-on pack's `library/LICENSES-<pack>.md` whose `library/index/<pack>.sqlite` is on the stick, sorted by pack id (a list over 4 MiB, Full Wikipedia's, only up to its article table); missing files give empty lists.

### Maps
Region packs live in `maps/` on the stick (see `docs/maps.md`). A missing folder means no regions, not an error. When `maps/` cannot be read, these endpoints return `503 maps_unavailable` (`/api/status` shows `maps.available: false` and `maps.error`).

- `GET /maps/<file>.pmtiles` → the file, with HTTP range support: `Accept-Ranges: bytes`; one `Range: bytes=a-b`, `a-`, or `-n` gives `206` with `Content-Range: bytes a-b/<len>`; a start at or past the end gives `416` with `Content-Range: bytes */<len>`; no Range (or several ranges, or another unit) gives `200` with the whole file. Also `ETag` and `Cache-Control: no-cache`. Only `.pmtiles` files listed in `/api/maps` are served (anything else is `404`). Same session check as every other path.
- `GET /api/maps` → `{ "regions": [MapRegion], "attribution": "© OpenStreetMap contributors", "attribution_md": string }`. `MapRegion` = `{ "id", "name", "built", "bounds": [w, s, e, n], "center": [lon, lat], "layers": [ { "kind": "basemap"|"hillshade"|"contours"|"overlays", "file", "url": "/maps/<file>", "size_bytes", "min_zoom", "max_zoom", "tile_type": "mvt"|"png", "bounds" } ], "gazetteer": { "file", "size_bytes", "place_count" } | null, "roads": { "file", "size_bytes" } | null, "size_bytes", "attribution": [string], "schema": "prepstick"|"protomaps", "overview": bool, "boxes"?: [[w, s, e, n]], "safety_pois"?: false }`. `schema` is the tile schema (`prepstick` for our own regional packs, `protomaps` for packs cut from a Protomaps basemap build); `overview` is true for the world overview pack (`region-world.json`), which the UI draws under the detailed regions; `/api/status` `maps.regions[]` also gets `"overview": bool`. `roads` is the road graph for directions (`roads-<region>.bin`); `/api/status` `maps.regions[]` also gets `"directions": bool`. `attribution_md` is `maps/ATTRIBUTION.md`, followed by the credits section of any region whose `region-<id>.json` has one (`credits_md`) that the file does not contain yet. Region add-ons (`map-build extract-region`) are detailed regions with `schema: "protomaps"` and `overview: false`; `boxes` lists the areas they cover (a region can be several boxes, for example the Nordic countries and Iceland), and "detailed region" checks (`spot`, `route`, `find_place`) use the boxes when they are given, else `bounds`. `safety_pois: false` (listed only then) marks an add-on whose gazetteer has no OpenStreetMap hospitals, pharmacies, shelters, and the like; `find_place` and `spot` then add a note.
- `GET /api/maps/places?q=<query>&limit=<n>&lat=<lat>&lon=<lon>` → `[ { "name", "kind", "lat", "lon", "region", "distance_km"?, "area"?, "overview"? } ]` (default limit 10, max 50). Matches from the detailed regions come first, then matches from the world overview (`overview: true`, with `area` = region and country, for example `"Île-de-France, France"`); a world town within 10 km of a regional match of the same name is left out. With `lat` and `lon`, results carry `distance_km`; regional matches are nearest first, and world matches put exact names first, then names that start with the query, then the rest, each nearest first. `kind` is one of `city`, `town`, `village`, `hamlet`, `suburb`, `neighbourhood`, `locality`, `peak`, `water`, `hospital`, `clinic`, `pharmacy`, `fuel`, `police`, `fire_station`, `shelter`, `assembly_point`, `drinking_water` (tagged for drinking in OpenStreetMap: `amenity=drinking_water`, or `drinking_water=yes` on a water feature), `water_source` (a well, tank, or water point not tagged as drinkable), `spring`; region add-on gazetteers (GeoNames) also have `school`, `airport`, `hut`, `camp`, `stream`, `waterfall`, `glacier`, `pass`, `island`, `beach`, `park`, and their places carry `area`. Kind words also match ("hospital", "gas station", "drugstore").
- `GET /api/maps/spot?lat=<lat>&lon=<lon>` → `{ "lat", "lon", "region": string | null, "outside_region": bool, "overview": bool, "notice": string | null, "nearby": [NearPlace], "nearest": { "settlement"?, "hospital"?, "shelter"?, "drinking_water"?, "fire_station"?, "police"?, "pharmacy"?: NearPlace } }` for "Ask about this spot". A point more than 0.1 degrees (about 10 km) outside every detailed region (its `boxes`, else its `bounds`) has `outside_region: true` and empty `nearby` and `nearest`; the UI then says the spot is outside the offline map instead of listing places hundreds of km away. When the world overview is on the stick, such a point has `overview: true`, `notice` = "No detailed map here. The world map shows towns and main roads only.", `nearby` = world-list towns within 8 km, and `nearest.settlement` = the closest world-list town within 50 km (no other groups). `region` and `outside_region` only count detailed regions. `NearPlace` = `{ "name", "kind", "lat", "lon", "distance_km", "direction" }`, where `direction` is the compass direction from the point to the place ("north", "southwest", ...) and distances are straight-line. `nearby` is up to 6 places of any kind within 8 km, closest first; `nearest` has the closest place of each group in the detailed regions around the point (those within 0.1 degrees of it; a region add-on on another continent is not searched), and a group with no place is left out. `region` is the detailed region whose boxes (or bounds) hold the point. Inside a region add-on built without OpenStreetMap safety places (`safety_pois: false`), `notice` says its place list has few or no hospitals, pharmacies, or shelters, so one listed far away may not be the nearest. Missing or out-of-range `lat`/`lon`: `400`. Elevation and flood zones are not in this response: the UI reads them from the Terrain-RGB and overlay tiles.
- `GET /api/maps/route?from=<lat>,<lon>&to=<lat>,<lon>&profile=car|foot` → `Route` = `{ "region", "profile": "car"|"foot", "distance_m", "time_s", "line": [[lon, lat], ...], "steps": [Step], "start": { "lat", "lon", "dist_m" }, "end": { "lat", "lon", "dist_m" }, "notice": string }`. `Step` = `{ "instruction", "road", "maneuver": "depart"|"turn"|"continue"|"ramp"|"arrive", "modifier": "left"|"slight left"|"sharp left"|"right"|"slight right"|"sharp right"|"uturn"|null, "distance_m", "time_s", "lat", "lon" }` (the step's start point). `start`/`end` are where the route meets the road and `dist_m` how far that is from the asked point. `notice` says roads may be closed or damaged after a disaster and the directions do not know it; the UI shows it with every route. `profile` defaults to `car`. Errors: `400` bad or missing `from`/`to`/`profile`; `404 no_roads` when no installed road graph covers both points; `404 no_detail` when the world overview is installed and a point is outside every detailed region (the message starts "No detailed map here."); `422 no_route` when a point is more than 3 km from a usable road or the two are not connected. The graph loads on the first request (about 0.1 s for a county, 9 s for a whole state). Decision: `docs/decisions/2026-11-14-directions-road-graph-and-ch.md`. There is no live GPS (`2026-11-14-directions-no-live-gps.md`): the start is the "I'm here" spot, a search result, or a tapped point.
- `GET /api/maps/pins` → `{ "version": 1, "pins": [Pin], "here": { "lat", "lon", "set_at" } | null }`. `Pin` = `{ "id", "name", "note", "lat", "lon", "created_at", "updated_at" }`. Stored in `data/pins.json`.
- `POST /api/maps/pins` body `{ "name"?, "note"?, "lat", "lon" }` → `Pin` (`400` for a point off the map; up to 5,000 pins; name up to 200 characters, note up to 2,000).
- `PATCH /api/maps/pins/{id}` body with any of `name`, `note`, `lat`, `lon` → `Pin`; `404` for an unknown id.
- `DELETE /api/maps/pins/{id}` → `204`; `404` for an unknown id.
- `PUT /api/maps/here` body `{ "lat", "lon" }` → `{ "lat", "lon", "set_at" }`: the manual "I'm here" spot (there is no GPS). `DELETE /api/maps/here` → `204`.

Chat tool: when a gazetteer is installed, the model also gets `find_place(query, near?)`. It returns up to 5 matches with coordinates and straight-line distances from `near` (a town), or from the "I'm here" spot when `near` is not given, and the stream sends `show_place` for the best match. Regional matches are listed first; a world overview match is written as "<name>, <area> (<kind>, world map only)", with a note that the world map shows towns and main roads only, and its `show_place` zoom is at most 10. From a point in a region add-on with `safety_pois: false`, it adds a note that the region's place list has few or no hospitals, pharmacies, or shelters, so a far match may not be the nearest.

Chat tool: when a road graph is installed too, the model also gets `get_directions(to, from?, profile?)`. `to` is a place name or kind; `from` is a town or place on the map, or left out to start at the "I'm here" spot; `profile` is `car` (default) or `foot`. The server routes to the 3 nearest matches (straight line from the start) and keeps the quickest. The tool result has the distance, time, up to 25 steps, and the closure notice, which the prompt tells the model to repeat; when a route was shown and the final answer does not say roads may be closed or damaged, the server appends the notice (`prepstick_maps::roads::NOTICE`) to the answer, streamed and stored. While "I'm here" is set, the map prompt says so, and a `from` (or `find_place` `near`) the user never wrote in the chat is dropped, so the tool starts at the spot. The self-check judge gets the newest 4 map tool results of the answer as grounding, and a rewrite after a flagged answer is told to keep the route. With no start (no `from` and no "I'm here"), the result tells the model to ask the user where they are starting; it never guesses. The stream sends `show_place` for the destination with `route` = `{ "from": [lat, lon], "from_name", "to": [lat, lon], "profile", "distance_m", "time_s" }`, saved in `messages.places` like other places; the UI links it as "Show the route to <name> on the map" (`#/map?from=<lat>,<lon>&to=<lat>,<lon>&profile=<p>&fname=..&tname=..`), which opens the directions panel with that route. Phones may call `GET /api/maps/route` and `GET /api/maps/spot` (both are `GET` under `/api/maps`).

### Phone access (LAN)
Off at every launch, turned on from Settings on the computer. Decisions: `docs/decisions/2026-11-14-phone-access-lan-exception.md`, `2026-11-14-phone-pairing-and-device-tokens.md`.

The server then runs a second listener on one private IPv4 address of the computer (`10/8`, `172.16/12`, `192.168/16`), port 47474 or a random free port when that is taken. The loopback listener does not change. Rules on the LAN listener:

- `Host` must be exactly `<lan ip>:<lan port>`, else `403 bad_host` (`localhost` and other names are refused).
- Static UI files (`GET`/`HEAD` outside `/api/`, `/maps/`, and `/library/`) need no auth, so the page can show the pairing screen. Other methods there: `405`.
- `POST /api/pair` needs no device but must pass the Origin check below.
- Everything else under `/api/`, `/maps/`, and `/library/` needs cookie `prepstick_device`. Missing, unknown, revoked or idle for 30 days: `401 pair_required`. The loopback session token (`X-Prepstick-Token` or `prepstick_session`) is not accepted.
- State-changing requests need `Origin: http://<lan ip>:<lan port>`, or `Sec-Fetch-Site: same-origin` when `Origin` is missing. Otherwise `403 bad_origin`. This includes `POST /api/pair`.
- Same CSP and security headers as loopback. No CORS headers.
- Turning phone access off, or removing a device, ends that device's open responses (an answer stream, a map file) at once.

Computer only (loopback; a phone gets `403 computer_only`):

- `GET /api/lan` → `LanStatus` = `{ "enabled", "url": "http://<ip>:<port>/" | null, "address" | null, "port" | null, "addresses": [ { "address", "interface" } ], "pairing": { "code", "url", "expires_at", "tries_left", "qr_svg" } | null, "pairing_ended": "paired" | "too_many_tries" | "expired" | "cancelled" | null, "devices": [Device] }`. `addresses` are this computer's private IPv4 addresses, best first (`192.168`, then `10`, then `172.16-31`). `pairing.url` is `http://<ip>:<port>/#/pair?code=<code>`; `pairing.qr_svg` is that URL as an SVG QR code made on the server (the UI shows it as a `data:` image). `pairing_ended` says why the last code stopped. `Device` = `{ "id", "name", "created_at", "last_seen" }`.
- `PUT /api/lan` body `{ "enabled": bool, "address"?: "<ipv4>" }` → `LanStatus`. With no `address`, the first of `addresses`. An address not in `addresses`: `400`. No private address: `409 no_network`. The port cannot be bound: `409 lan_bind_failed`. Off also ends the pairing code.
- `POST /api/lan/pairing` → `LanStatus` with a new code (replaces the old one). Phone access off: `409 lan_off`.
- `DELETE /api/lan/pairing` → `LanStatus` (code ended, `pairing_ended: "cancelled"`).
- `DELETE /api/lan/devices/{id}` → `204`; `404` for an unknown id.

Phone (LAN listener only; `404` on loopback):

- `POST /api/pair` body `{ "code": "123456", "name"?: string }` → `{ "device": Device }` and `Set-Cookie: prepstick_device=<token>; HttpOnly; SameSite=Strict; Path=/; Max-Age=34560000`. `name` (up to 60 characters) defaults to a guess from the User-Agent ("iPhone", "iPad", "Android phone", "Phone"). Errors: `403 bad_code` (message says how many tries are left), `403 code_used_up` (the 5th wrong try ends the code), `403 code_expired` (no code, used, or past 5 minutes), `429 too_many_attempts` (more than 10 tries a minute from all clients), `409 too_many_devices` (10 paired).

Permission split (`auth::lan_allowed`, decision `2026-11-14-lan-allow-list.md`). Default deny: a route not in this table is computer only (`403 computer_only` for a paired phone). When you add a route that phones should use, add it to `lan_allowed` and here.

| Route | Computer | Phone |
|---|---|---|
| `GET /api/status`, `GET /api/about`, `GET /api/settings` | yes | yes |
| `POST /api/heartbeat` | yes | yes (own deadline) |
| `/api/chats` and everything under it (including sending photos and `GET /api/chats/{id}/images/{image_id}`) | yes | yes |
| `/api/notes` and everything under it | yes | yes |
| `POST /api/transcribe` (voice input; the phone records with its file input) | yes | yes |
| `/api/lock` and everything under it | yes | no |
| `GET` under `/api/library`, `/api/maps`, `/maps` | yes | yes |
| `GET /library/files/...`, `GET /library/original/{id}` (original PDFs and pictures, "Library originals") | yes | yes |
| `/api/documents` and `/api/documents/{id}` | yes | yes |
| `/api/maps/pins`, `/api/maps/pins/{id}`, `/api/maps/here` | yes | yes |
| `POST /api/quit` | yes | no |
| `PUT /api/settings` | yes | no |
| `POST /api/models/switch` | yes | no |
| `/api/lan` and everything under it | yes | no |
| `POST /api/pair` | no (`404`) | yes, before pairing |
| anything else | yes | no |

With the passphrase lock set and locked, chats, notes and pins answer `423 locked` to phones too; unlocking happens only on the computer (see "Passphrase lock").

`GET /api/status` gains `"lan": { "enabled", "url"?, "client": "computer" | "phone", "device": Device | null }` (`url` only for the computer). An unpaired phone gets `401 pair_required` from `/api/status`; the UI then shows its pairing screen (route `#/pair?code=<code>` fills the code in). The computer shows a banner while `enabled`; a phone hides computer-only controls.

Heartbeats from a phone set that phone's own deadline. Prep Stick quits when the computer's deadline has passed and no phone's deadline is ahead, so a phone in use keeps it running and a phone closing its tab never shortens the computer's deadline.

Device tokens are 32 random bytes (hex). `data/devices.json` keeps only their SHA-256, with id, name, `created_at`, `last_seen` (written at most hourly).

### UI routes
The SPA uses hash routes so the server only serves `/`: `#/chat/<id>`, `#/library` (and `#/library?q=<query>`), `#/library/browse?pack=<id>&category=<name>&letter=<A-Z or %23>&title=<prefix>&all=1` (browse; `pack=documents` for the user's files; `all=1` lists a whole pack A to Z instead of its categories; the id `browse` is reserved), `#/library/<id>?p=<passage>`, `#/notes` (and `#/notes/<id>` for one note), `#/documents`, `#/map` (and `#/map?lat=<lat>&lon=<lon>&z=<zoom>&name=<label>` to open the map at a place with a marker), `#/settings`, `#/about`. Rendered `prep://library/<id>#<passage>` links are rewritten to `#/library/<id>?p=<passage>`.

## Update screen (launcher)

Served by the launcher, not the app server, before the app starts: at start when an update file is offered, and by the new launcher during `--apply`. It listens on `127.0.0.1` on its own random port with its own session token (`docs/decisions/2026-11-16-update-screen-and-hand-off.md`). Every response is `Cache-Control: no-store`, `Referrer-Policy: no-referrer`, `X-Content-Type-Options: nosniff`, with a CSP of `default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`. A wrong Host gets `403`. An `/api/*` request without the right token gets `401`; a POST needs an `Origin` of this listener (`http://127.0.0.1:<port>` or `http://localhost:<port>`), or `Sec-Fetch-Site: same-origin` when it sends no `Origin`, else `403`.

- `GET /?t=<token>` → the page (`crates/launcher/assets/update.html`), with `data-theme` on `<html>` from the app's `theme` setting (`dark` when unset); `update.css`, `update.js` and `fonts/{barlow-400,barlow-condensed-700,jetbrains-mono-500}.woff2` beside it. The page removes the token from the address bar.
- `GET /api/state` (header `x-prepstick-token`) → `{ "screen": "offer"|"apply", "phase", "stick": {version, date}|null, "update": {version, date}|null, "file": {name, location, bytes, kind}|null, "free_bytes", "total_bytes", "progress": {phase, done, total, file, label}|null, "plan": { "plan": Plan, "room": Room|null, "choices" }|null, "message", "can_retry", "can_start", "outcome", "next_url", "addons_out_of_date": [{component, title, have, download, must_replace}], "theme" }`. Phases: offer `offer`, `no_keys`, `addons` (only out-of-date add-ons to list), `handing_off`, `failed`, `starting`; apply `preparing`, `ready`, `running`, `done`, `failed`, `starting`. `kind` is `update`, `repair`, `install` or `addon`. When `next_url` is set the page goes there. An add-on file offered at start is applied in the same screen: Update turns `screen` to `apply` (`docs/decisions/2026-11-16-add-ons-at-start.md`). `Plan` and `Room` are `prepstick_apply::Plan` and `Room` (`case` is `enough`, `after_deleting`, `not_enough` or `too_small`).
- `POST /api/action` (header `x-prepstick-token`) body one of `{ "action": "update", "choices"? }`, `{ "action": "not_now" }`, `{ "action": "plan", "choices" }`, `{ "action": "delete_backup", "name" }`, `{ "action": "open_stick" }` → `202`, or `503 busy` when the screen has not taken the earlier actions yet. `choices` = `{ "leave_out": [id], "backup": "stick"|"folder"|"skip", "backup_folder"?, "agree_in_place" }`.

### Install screen (the digital edition)

The same listener, page and rules, with `screen: "install"`, when the launcher starts outside a stick with a full update file beside it (`docs/decisions/2026-11-16-digital-edition-install.md`). The state adds `drives: [{ mount, name, fs, total, free, ok, message, note }]` (removable, writable drives, each checked: `ok` false with `message` saying why, `note` for NTFS and APFS) and `target` (the mount picked, or `null`). Before a drive is picked (and again after Back), `total_bytes` is the release's `min_stick_bytes`. Phases: `no_keys`, `moved` (started from a translocated macOS copy: only `message` and Close), `drives`, `preparing`, `ready`, `running`, `done`, `failed`, `closed`. Actions: `{ "action": "pick", "mount" }` (a mount from `drives`), `{ "action": "refresh" }`, `{ "action": "back" }` (to the drive list), `{ "action": "plan", "choices" }` and `{ "action": "update", "choices" }` (only `leave_out` matters), `{ "action": "open_stick" }` (opens the drive after the install), `{ "action": "quit" }` (the launcher exits; it also exits after 30 idle minutes).
