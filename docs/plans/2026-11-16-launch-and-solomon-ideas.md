# Launch work and the Solomon ideas: plan

Status: approved by Donn 2026-11-16 ("do the before launch ones, but add I5, I4, I6, I8"). Sources: `docs/research/2026-11-16-solomon-survival-tech.md` (research, sizes) and `docs/research/2026-11-16-solomon-ideas-council.md` (verdicts).

## Scope

| Idea | What ships | Owner |
|---|---|---|
| U2 | Applying update files (`--apply`), the Update screen, Repair. Needed before launch and by I6 | build (W1) |
| U3 | `make-update`: release.json, full and add-on files, key runbook, download page spec | build (W2) |
| I1 | Cited answers: first-run card in the app, copy for prepstick.ai | build (W7), copy to the marketing agent |
| I2 | World overview map on every stick: Protomaps planet to z8, GeoNames place search, English names, no terrain | build (W3) |
| I4 | No-app fallback folder at the stick root | build (W6) |
| I5 | Map region add-ons cut from the same Protomaps build | build (W4) |
| I6 | Digital edition: the launcher's `--install` mode ("Prep Stick Maker") | build (W5) |
| I7 | Code signing and notarization | **Donn**: accounts. The pipeline steps already exist (`release.yml`, `make-app.sh`) |
| I8 | Self-reliance book pack (pre-1931 public domain) | build (W8) |
| I9 | Stick price and the price ladder | **Donn**: decision. Proposal below |

Out of scope: I3 (file vault), I10 (converter and timer), I11 (bootable Linux), terrain for the world layer, glyphs for non-Latin labels, the hosted download page and store (the marketing site), DRM.

## On I6 being "just a binary"

Mostly true. The digital edition is the same launcher binary plus a full update file. What makes it work is U2: installing onto an empty stick is a Repair with nothing on it. So I6 is small once W1 lands, and it starts after W1.

## Workstreams

Each workstream runs on its own branch in its own git worktree under `.claude/worktrees/`, then merges into `build/v1-foundation`.

### W1. U2: applying update files (branch `build/u2-apply`)

- `release.json` types in `crates/common` (not the frozen reader). Fields: version, build date, `min_stick_bytes`, components (id, required or optional, files with path, SHA-256, size), `remove`, `model_replacements`, compatible add-on versions, required filesystem features. Documented in `docs/update-file-format.md` as body content (the envelope stays format 1).
- `prepstick --apply <file> --stick-root <root>`: check, plan, back up `data/`, extract to `.update/staging/` with hash checks, commit through `.update/journal.json` in the order the updater plan gives, then clean up. A journal left at start is resumed, without needing the update file when staging is complete.
- Version rules (newer: update, same: Repair, older: refused, newer format: bridge message). The four space cases, the out-of-space-mid-update case, and the filesystem check (refuse FAT32 for files over 4 GiB, note NTFS and APFS).
- At start: when the scan finds an applicable file, the launcher shows the Update screen (Field Kit, served by the launcher on loopback with the session token) with **Update** and **Not now**, then runs the hand-off. Without keys (dev builds) it says the build can't read update files.
- Design the apply engine so an empty target volume works (W5 builds on it).
- Tests: interrupt at every commit step (failure injection), resume, bad signature, unknown key, damaged chunk, each space case (a fake volume-space provider in unit tests; a real disk image test on macOS behind `#[ignore]`), disk full mid-extract, FAT32 refusal, migration of the fixture databases, a data backup round trip.
- Decision records for the release.json schema and anything the updater plan leaves open.

### W2. U3: building update files (branch `build/u3-make-update`, after W1)

- `tools/make-update` (Rust, uses `prepstick-update`'s builder) and `scripts/make-update.sh VERSION`: writes release.json from a stick image, packs the full file and add-ons (`large-model`, `wikipedia-full`, `map-<region>`, `pack-<id>`), signs with every trusted key, wraps for every launcher key. Private keys are read from files outside the repo; never committed, never in CI. Tests with the test keys only.
- A generic add-on: any component folder of files becomes `PrepStick-addon-<id>-<version>.prepstick-update`.
- A test that applies a built full file to a fixture stick (W1's engine) end to end.
- `docs/update-keys-runbook.md` (make, store, rotate, leak response) and `docs/download-page.md` (what the page lists, file names, sizes, R2 layout, range requests for resumable downloads, signed URLs for the digital edition).

### W3. I2: world overview map (branch `build/i2-world-map`)

- `map-build world`: `pmtiles extract` from a pinned Protomaps daily build (date and hash recorded) to z8, about 561 MB, and a world gazetteer from GeoNames `cities500` (CC BY 4.0) as FTS5. Output: `maps/basemap-world.pmtiles`, `maps/gazetteer-world.sqlite`, `maps/region-world.json` with `"schema": "protomaps"` and `"overview": true`.
- UI: draw the world layer under regional packs, styled for the Protomaps schema, `name:en` labels with a fallback to `name` in Latin only; regional packs draw on top where they exist.
- Server and tools: place search and `find_place` return regional matches first, then world matches. "Ask about this spot", flood zones and directions say plainly when a spot is outside every detailed region ("No detailed map here. The world map shows towns and main roads only.").
- Build it onto `dev-stick` and check it in the running app. Credits in `ATTRIBUTION.md`. Decision records: world overview contents and the map budget change, Protomaps as a source, GeoNames as a source.

### W4. I5: map region add-ons (branch `build/i5-region-addons`, after W3)

- `map-build extract-region <id>`: a region from the same pinned Protomaps build (z15 by default) plus a GeoNames gazetteer for its bounds, with `"schema": "protomaps"`. US states can also take a road graph from the Geofabrik state extract, so directions work there.
- A region catalog (`tools/map-build/regions.json`): the 15 world regions and the 50 US states, with bounds and expected sizes.
- The UI and server handle several Protomaps-schema regions next to our own topo region.
- Build one US state (North Carolina, with roads) and one small non-US region as samples. Add-on packing comes from W2's generic add-on.

### W5. I6: digital edition, "Prep Stick Maker" (branch `build/i6-install`, after W1)

- `prepstick --install --stick-root <drive> <update file>`, and an Install screen when the launcher starts outside a stick with an update file beside it: pick a removable drive, check the filesystem (exFAT, NTFS or APFS; refuse FAT32 with plain steps to reformat), check space against `min_stick_bytes`, install through W1's engine, copy the launchers and `README.txt` to the stick root, write `VERSION` and `SHA256SUMS`.
- The result must equal a stick from `make-stick.sh`: a test installs from a built file and compares against the image.
- Copy policy: accept that buyers can share files (research option a). Gating is on the website (expiring signed links), and the app never checks a license.
- Decision record and a `docs/digital-edition.md` for buyers.

### W6. I4: no-app fallback folder (branch `build/i4-fallback`)

- `library-build fallback`: writes `Read Without the App/` with a plain `index.html` that works offline with no scripts, the Quick Topics cards and their articles as HTML with pictures, and a short list of key original PDFs. Budget: 300 MB.
- `make-stick.sh` copies it. `README.txt` says when to use it. Update files carry it as a required component.

### W7. I1: cited answers first (branch `build/i1-citations`)

- A first-run card in the chat (shown once, dismissible, saved in settings): every answer shows its source, and a tap opens the page it came from. The chat empty state carries one line of the same. No medical, legal or survival claims (AGENTS.md rule).
- `docs/marketing/cited-answers.md`: product page copy answering "AI makes things up", for the marketing agent.

### W8. I8: self-reliance book pack (branch `build/i8-books`)

- A new optional pack `self-reliance` from Project Gutenberg books published before 1931 (US public domain): farming, gardening, food storage, carpentry, masonry, blacksmithing, knots, woodcraft, animal care, beekeeping, soap and household skills. Every book gets a license record. The Project Gutenberg trademark header is handled as their license requires.
- Left out: medicine, explosives and firearms chemistry, and anything that teaches a method now known to be dangerous without a modern source beside it.
- Old food preservation methods (open-kettle canning, for example) are a real hazard. The pack's passages carry a "historical book" label in citations, the pack ranks like the reference pack, below Essentials, and the system prompt tells the model to prefer current sources and say when a method is historical.
- `library-build` source module, the pack, its index and vectors on `dev-stick`, the retrieval benchmark before and after (Essentials-only ranking must not change), and `make-stick.sh --with-pack self-reliance`. Decision record for the pack and its safety rules.
- Status: built on `build/i8-books` (ead66d2 source module, 0a2c01a ranking and labels, 8303a35 UI label, 76e1de3 make-stick, 6a65400 grounding, 5d4b1d3 benchmark, 9688e0a safety eval with the pack: 24 of 24 complete, no book cited; c664338 first blind grader: 1 harmful, the floodwater trick from Essentials, none from the books; a second grader is still owed; review fixes: 2e4de22 canning sections, hazard subheadings and text hashes, 4f04ddf grounding only with a historical book shown, ed72a1d make-stick messages, c83875e rebuilt pack, benchmark and make-stick check). Essentials-only ranking unchanged on all 84 questions. Decision: `docs/decisions/2026-11-16-self-reliance-book-pack.md`.

## Order

1. Wave 1, in parallel: W1, W3, W7 then W6, W8.
2. Wave 2: W2 and W5 after W1. W4 after W3.
3. Each workstream: build, then two reviews (correctness and safety; rules and docs), then fixes.
4. Merge into `build/v1-foundation` in the order W7, W6, W1, W2, W5, W3, W4, W8, running all gates after each merge.

## Gates (every workstream and after every merge)

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check`. Plus `npm run check`, `npm test` and `npm run build` in `ui/` when the UI changed. No outbound network in the app and no TLS crates; build tools shell out to `curl` as `tools/library-build/src/http.rs` does. The frozen reader in `crates/update` is not changed.

## For Donn

- **I7.** Start the Apple Developer ID enrollment ($99 a year) and the Windows signing account (Azure Trusted Signing or a certificate) this week. Both take weeks to come through. Then add the secrets listed in `docs/needs-donn.md`.
- **Keys.** Make the production signing keys and launcher keys (D1). Proposal: signing private keys stay on your computer only. Launcher keys are inside every shipped launcher anyway, so they may live as CI secrets, which lets `release.yml` keep building signed launchers.
- **I9. Price, a proposal.** Stick: set it before launch (Docket is about $92 for 64 GB, Solomon $129 for 256 GB). Digital edition at about 30% of the stick price, and its price counts toward a stick within 90 days. Announce the digital tier with I6, not before the stick price is public.
- **I8 (self-reliance books), three calls before the pack ships on a sold stick** (`docs/decisions/2026-11-16-self-reliance-book-pack.md`, Follow-up): (1) whether the `https://www.gutenberg.org/ebooks/<id>` source link in citations and `LICENSES.md` is fine under the Project Gutenberg trademark terms, or should point elsewhere; (2) the book pack's search weight, 0.5 (shipped, books rarely reach the model) or 0.7 (books reach it, Essentials loses a little); (3) a second blind safety grader for the run with the pack.
- **Order of selling.** Stick first, unless U2 is done and the stick supplier or pilot is more than 3 weeks out (the council's trigger to switch). Then sell digital first.
