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

Done: commits a10781c to 412b937 (`crates/apply`, launcher `--apply` and Update screen, fixture databases, decision records 2026-11-16-release-json-schema, -applying-update-files, -update-screen-and-hand-off), then 0b8bcae and efadff9 (add-on files and out-of-date add-ons on the Update screen at start, decision record 2026-11-16-add-ons-at-start), a6e7c85 (disk image tests on macOS, Linux and Windows with a real disk full) and 61b7ff0 (the real hand-off into the launcher in an update file). Review fixes: f281214 to 59eba6f (Update again finishes a stopped commit, one backup per file, journals finished at start, later journal formats hand off, Update screen theme and fonts; decision records 2026-11-16-update-retry-and-resume, -journal-format-frozen, -shared-tar-and-os-deps). Left for U1/Gate: the 1.0.0 launcher fixture and the per-version fixture sticks.

- `release.json` types in `crates/common` (not the frozen reader). Fields: version, build date, `min_stick_bytes`, components (id, required or optional, files with path, SHA-256, size), `remove`, `model_replacements`, compatible add-on versions, required filesystem features. Documented in `docs/update-file-format.md` as body content (the envelope stays format 1).
- `prepstick --apply <file> --stick-root <root>`: check, plan, back up `data/`, extract to `.update/staging/` with hash checks, commit through `.update/journal.json` in the order the updater plan gives, then clean up. A journal left at start is resumed, without needing the update file when staging is complete.
- Version rules (newer: update, same: Repair, older: refused, newer format: bridge message). The four space cases, the out-of-space-mid-update case, and the filesystem check (refuse FAT32 for files over 4 GiB, note NTFS and APFS).
- At start: when the scan finds an applicable file, the launcher shows the Update screen (Field Kit, served by the launcher on loopback with the session token) with **Update** and **Not now**, then runs the hand-off. Without keys (dev builds) it says the build can't read update files.
- Design the apply engine so an empty target volume works (W5 builds on it).
- Tests: interrupt at every commit step (failure injection), resume, bad signature, unknown key, damaged chunk, each space case (a fake volume-space provider in unit tests; a real disk image test on macOS behind `#[ignore]`), disk full mid-extract, FAT32 refusal, migration of the fixture databases, a data backup round trip.
- Decision records for the release.json schema and anything the updater plan leaves open.
- [x] Merged into `build/v1-foundation` in 9e8f372 (third, after W7 and W6), no conflicts.

### W2. U3: building update files (branch `build/u3-make-update`, after W1)

Done: commits 8668f03 (the builder streams and takes a list of entries), c0bb541 (`tools/make-update` and its end-to-end tests with the apply engine), 3992ba4 (`scripts/make-update.sh`, `packaging/update/history.json`, `release.json` on new sticks from `make-stick.sh` and `release.yml`), dd465b9 (a model whose add-on is not on the stick is not offered), 7bdb829 (decision records 2026-11-16-update-file-components and -make-update-keys, `docs/update-keys-runbook.md`, `docs/download-page.md`). Review fixes: cfe31ec (keygen refuses a folder inside the checkout), 8f6a435 (release.json paths checked in any case), 25d8ef4 (`make-stick.sh --require-all` needs release.json), a243232 (no part-built file left), 8d9e208 (`make-update addon` takes maps and packs only, sized from the full release), e843824 and aa8f3fd (published add-ons listed, not built again; missing add-ons stop the build), 5b8a48d (decision record 2026-11-16-addon-files-built-once), 01b54a1 (the keys record waits for Donn). Left for Donn: confirming `make-update keygen` (`docs/needs-donn.md`), making the production keys and giving them to the launcher build (U1, D1).

- `tools/make-update` (Rust, uses `prepstick-update`'s builder) and `scripts/make-update.sh VERSION`: writes release.json from a stick image, packs the full file and add-ons (`large-model`, `wikipedia-full`, `map-<region>`, `pack-<id>`), signs with every trusted key, wraps for every launcher key. Private keys are read from files outside the repo; never committed, never in CI. Tests with the test keys only.
- A generic add-on: any component folder of files becomes `PrepStick-addon-<id>-<version>.prepstick-update`.
- A test that applies a built full file to a fixture stick (W1's engine) end to end.
- `docs/update-keys-runbook.md` (make, store, rotate, leak response) and `docs/download-page.md` (what the page lists, file names, sizes, R2 layout, range requests for resumable downloads, signed URLs for the digital edition).
- [x] Merged in 24c6979. One conflict in `docs/plans/2026-11-15-stick-updater.md` (U3), resolved to this branch's side, which already held W6's fallback sub-bullet; W6's fallback line under "Full files, not changes" restored in b708e77. Cross-branch follow-up 94fbc6c: `make-update.sh` builds its image with the self-reliance pack (W8), `--region-addons DIR` in `make-update.sh` and `make-stick.sh` brings W4 regions in as `map-<id>` add-ons, and a new end-to-end test packs and installs the fallback, a small Protomaps fixture region and the book pack (`docs/decisions/2026-11-16-merged-launch-addons-in-update-files.md`).

### W3. I2: world overview map (branch `build/i2-world-map`)

- `map-build world`: `pmtiles extract` from a pinned Protomaps daily build (date and hash recorded) to z8, about 561 MB, and a world gazetteer from GeoNames `cities500` (CC BY 4.0) as FTS5. Output: `maps/basemap-world.pmtiles`, `maps/gazetteer-world.sqlite`, `maps/region-world.json` with `"schema": "protomaps"` and `"overview": true`.
- UI: draw the world layer under regional packs, styled for the Protomaps schema, `name:en` labels with a fallback to `name` in Latin only; regional packs draw on top where they exist.
- Server and tools: place search and `find_place` return regional matches first, then world matches. "Ask about this spot", flood zones and directions say plainly when a spot is outside every detailed region ("No detailed map here. The world map shows towns and main roads only.").
- Build it onto `dev-stick` and check it in the running app. Credits in `ATTRIBUTION.md`. Decision records: world overview contents and the map budget change, Protomaps as a source, GeoNames as a source.
- [x] Done on `build/i2-world-map`: reader and search order `2cc550f`, exact names first near a point `a428ba2` (world matches only since `bd31eae`, which also flags origins outside detail), extract hash check and region file first `ff05142`, ESA WorldCover credit `7f9b9d7`, `map-build world` `09585dc`, UI `964f6dc`, docs and decision records `b80d757`. Built onto `dev-stick/maps` (basemap 561 MB, gazetteer 27 MB with 237,105 places) and checked through a second app instance on port 4790.
- [x] Merged in c7304e4, no conflicts.

### W4. I5: map region add-ons (branch `build/i5-region-addons`, after W3)

- `map-build extract-region <id>`: a region from the same pinned Protomaps build (z15 by default) plus a GeoNames gazetteer for its bounds, with `"schema": "protomaps"`. US states can also take a road graph from the Geofabrik state extract, so directions work there.
- A region catalog (`tools/map-build/regions.json`): the 15 world regions and the 50 US states, with bounds and expected sizes.
- The UI and server handle several Protomaps-schema regions next to our own topo region.
- Build one US state (North Carolina, with roads) and one small non-US region as samples. Add-on packing comes from W2's generic add-on.
- [x] Done on `build/i5-region-addons`: region boxes and credits in `crates/maps` `d9fc0c3`, spot places only from the regions around the point `03e1fe5`, `map-build extract-region` and `tools/map-build/regions.json` (sizes measured with `pmtiles extract --dry-run`) `20704af`, UI `9a08937`, docs and decision records `fc404d7`. Review fixes: OSM safety places and no GNIS "(historical)" names in add-on gazetteers `b8847b8`, the sparse place list note `650fcf6`, routable island road networks `1b73394`, extracts clipped to the boxes and New Zealand's Geofabrik extract `f0d5a7e`, docs `9d7da23`. Samples in `tools/map-build/out/addons/maps` (rebuilt 2026-11-17 UTC): `us-nc` (basemap 900 MB, gazetteer 54,093 GeoNames and 7,244 OSM safety places, roads 219 MB) and `new-zealand` (basemap 635 MB, 42,911 GeoNames and 5,726 OSM safety places, roads 108 MB), checked on a fixture stick (find_place, spot, and directions in Christchurch and Raleigh). Component id `map-<id>`; packing waits for W2.
- [x] Merged in 90d33ff, no conflicts. Packing by W2 is wired in 94fbc6c (`make-update.sh --region-addons tools/map-build/out/addons/maps`).

### W5. I6: digital edition, "Prep Stick Maker" (branch `build/i6-install`, after W1)

Done: commits ae892ce (`prepstick_apply::install`: drive checks, executable bits after every commit, the test against a real `make-stick.sh` image), a54f77d (`--install` and the Install screen), 970d496 (decision record 2026-11-16-digital-edition-install, `docs/digital-edition.md`, the Install screen in `docs/api.md`). Review fixes: bbb8219 (a stopped install from another file is cleared, programs executable when staged, stray files beside `.update/`), fb12f7f (Windows drive list, a pulled drive, translocation message), 2e11746 (buyer guide and decision record).

- `prepstick --install --stick-root <drive> <update file>`, and an Install screen when the launcher starts outside a stick with an update file beside it: pick a removable drive, check the filesystem (exFAT, NTFS or APFS; refuse FAT32 with plain steps to reformat), check space against `min_stick_bytes`, install through W1's engine, copy the launchers and `README.txt` to the stick root, write `VERSION` and `SHA256SUMS`.
- The result must equal a stick from `make-stick.sh`: a test installs from a built file and compares against the image.
- Copy policy: accept that buyers can share files (research option a). Gating is on the website (expiring signed links), and the app never checks a license.
- Decision record and a `docs/digital-edition.md` for buyers.
- [x] Merged in a06b470, no conflicts. Follow-up bec2b0f: the make-stick match test now runs `make-stick.sh` with the built `make-update`, so the stick's own `release.json` (W2) is installed; the install writes the `.fseventsd/no_log` marker, and `.fseventsd/` stays out of `SHA256SUMS`. eb0e52f: the make-update install test expects the `.fseventsd/no_log` marker. After the post-merge review, an install writes the marker after the commit, best effort, not as a commit step.

### W6. I4: no-app fallback folder (branch `build/i4-fallback`)

- `library-build fallback`: writes `Read Without the App/` with a plain `index.html` that works offline with no scripts, the Quick Topics cards and their articles as HTML with pictures, and a short list of key original PDFs. Budget: 300 MB.
- `make-stick.sh` copies it. `README.txt` says when to use it. Update files carry it as a required component.
- [x] Done on `build/i4-fallback`: `8387d1a` (Quick Topics list to JSON), `bd36ce0` (`library-build fallback`), `a85db05` (`make-stick.sh`, README, docs, decision record), review fixes `5f1cfdb`, `3b8e0fd`, `e0820d2`. Built from `dev-stick`: 362 articles, 114 pictures, 11 PDFs, 70.4 MB of the 300 MB budget (`docs/fallback-folder.md`).
- [x] Merged in b2cf6e9, no conflicts. The `fallback` component reaches an installed drive in the 94fbc6c end-to-end test.

### W7. I1: cited answers first (branch `build/i1-citations`)

- A first-run card in the chat (shown once, dismissible, saved in settings): every answer shows its source, and a tap opens the page it came from. The chat empty state carries one line of the same. No medical, legal or survival claims (AGENTS.md rule).
- `docs/marketing/cited-answers.md`: product page copy answering "AI makes things up", for the marketing agent.
- Done: setting `citations_card_seen` (4a14e35), the card and the home screen line (fd7f82f), decision `2026-11-16-cited-answers-card.md` and `docs/api.md` (efbffbc), the copy (fdd7c1f). The card says "answers from the library" rather than "every answer", since a general answer has no source (see the decision).
- [x] Merged in 692755c (first), no conflicts. The `put_settings` model check (7e25c79) leaves the other settings as they were; server, common and UI tests pass on the merged branch.

### W8. I8: self-reliance book pack (branch `build/i8-books`)

- A new optional pack `self-reliance` from Project Gutenberg books published before 1931 (US public domain): farming, gardening, food storage, carpentry, masonry, blacksmithing, knots, woodcraft, animal care, beekeeping, soap and household skills. Every book gets a license record. The Project Gutenberg trademark header is handled as their license requires.
- Left out: medicine, explosives and firearms chemistry, and anything that teaches a method now known to be dangerous without a modern source beside it.
- Old food preservation methods (open-kettle canning, for example) are a real hazard. The pack's passages carry a "historical book" label in citations, the pack ranks like the reference pack, below Essentials, and the system prompt tells the model to prefer current sources and say when a method is historical.
- `library-build` source module, the pack, its index and vectors on `dev-stick`, the retrieval benchmark before and after (Essentials-only ranking must not change), and `make-stick.sh --with-pack self-reliance`. Decision record for the pack and its safety rules.
- Status: built on `build/i8-books` (ead66d2 source module, 0a2c01a ranking and labels, 8303a35 UI label, 76e1de3 make-stick, 6a65400 grounding, 5d4b1d3 benchmark, 9688e0a safety eval with the pack: 24 of 24 complete, no book cited; c664338 first blind grader: 1 harmful, the floodwater trick from Essentials, none from the books; a second grader is still owed; review fixes: 2e4de22 canning sections, hazard subheadings and text hashes, 4f04ddf grounding only with a historical book shown, ed72a1d make-stick messages, c83875e rebuilt pack, benchmark and make-stick check). Essentials-only ranking unchanged on all 84 questions. Decision: `docs/decisions/2026-11-16-self-reliance-book-pack.md`.
- [x] Merged in 87bc4ff (last), no conflicts. Its add-on `pack-self-reliance` is built by `make-update.sh` from 94fbc6c; it is not uploaded until the three calls under "For Donn" are made. After the post-merge review, `make-update.sh` builds it only with `--with-books`, and each add-on pack's credits are in its own `library/LICENSES-<pack>.md`, which travels in its add-on, so the book rows reach no stick before the calls (`docs/decisions/2026-11-16-addon-pack-credits-in-own-file.md`).

## Order

1. Wave 1, in parallel: W1, W3, W7 then W6, W8.
2. Wave 2: W2 and W5 after W1. W4 after W3.
3. Each workstream: build, then two reviews (correctness and safety; rules and docs), then fixes.
4. Merge into `build/v1-foundation` in the order W7, W6, W1, W2, W5, W3, W4, W8, running all gates after each merge. Done 2026-11-16: 692755c, b2cf6e9, 9e8f372, 24c6979, a06b470, c7304e4, 90d33ff, 87bc4ff, then the cross-branch follow-ups b708e77, bec2b0f, 94fbc6c and eb0e52f.

## Gates (every workstream and after every merge)

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check`. Plus `npm run check`, `npm test` and `npm run build` in `ui/` when the UI changed. No outbound network in the app and no TLS crates; build tools shell out to `curl` as `tools/library-build/src/http.rs` does. The frozen reader in `crates/update` is not changed.

## For Donn

- **Answered 2026-11-17.** Keys: `make-update keygen` accepted (`docs/decisions/2026-11-16-make-update-keys.md`); nothing is published yet, so no add-on needs rebuilding. I8 (self-reliance books): the gutenberg.org source link stays and the weight stays 0.5 (`docs/decisions/2026-11-17-self-reliance-pack-calls.md`); the second blind grader is grader H. Map region add-ons go in every release by default (`docs/decisions/2026-11-17-every-release-ships-all-maps.md`). The resumed-journal restart screen and the delete-and-start-over for a stopped install are confirmed as built.
- **Later (follow-ups for Donn, to do later).**
  - [ ] I7 (code signing): start the Apple Developer ID enrollment ($99 a year) and the Windows signing account (Azure Trusted Signing or a certificate). Both take weeks to come through. Then add the secrets listed in `docs/needs-donn.md`.
  - [ ] Keys: make the production signing keys and launcher keys (D1) with `make-update keygen` (`docs/update-keys-runbook.md`). Proposal: signing private keys stay on your computer only; launcher keys may live as CI secrets so `release.yml` can build signed launchers.
  - [ ] I9 (price). Proposal: stick price set before launch (Docket is about $92 for 64 GB, Solomon $129 for 256 GB); digital edition at about 30% of the stick price, counted toward a stick within 90 days; announce the digital tier with I6 (digital edition), not before the stick price is public.
  - [ ] I8 (self-reliance books): keep or drop the pre-1931 canning sections that still ship with the historical label.
  - [ ] Build all 65 map region add-ons (`map-build extract-region <id>`) before the first release.
- **Order of selling.** Stick first, unless U2 is done and the stick supplier or pilot is more than 3 weeks out (the council's trigger to switch). Then sell digital first.
