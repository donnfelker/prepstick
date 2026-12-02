# Competitor research: Solomon Survival Tech (Solomon Drive, Solomon Digital)

- Date: 2026-11-16
- Method: fetched every page on https://go.solomonsurvivaltech.com (home, product, digital, getting started, terms, privacy, refunds), the FAQ structured data and troubleshooting text inside those pages, their product screenshots, and the frames of their only YouTube video. Web searches for third-party reviews, Reddit, and Amazon found nothing about this product. Map sizes below were measured with `pmtiles extract --dry-run` against the live Protomaps and Mapterhorn planet files (this reads the archive directory only and downloads no tiles). "Unknown" means I could not verify it.
- Earlier research: `docs/research/2026-11-06-competitors.md`.

## Summary

- **What it is.** A 256 GB USB drive ($129, back-ordered about 3 weeks) or a $39 download, holding a browsable offline library: English Wikipedia in summary form (7M+ articles), 6,500+ public-domain books in 119 topic folders, offline maps, a password-encrypted file folder, a few utilities, and a bootable Linux partition. Windows, macOS, and Linux launchers open a desktop app called "Solomon Drive Interface". Seller: Solomon Solutions LLC, Minnesota law.
- **No AI, on purpose.** Their FAQ: "No, and that's on purpose ... not a chatbot that can confidently make things up." They sell against AI drives. Prep Stick needs a plain answer to that line (cited passages, safety eval, open the source page).
- **Worldwide maps: yes, in the Digital edition.** 15 downloadable regions, North America to New Zealand; the Drive ships North America only. Their map screenshot credits "Protomaps © OpenStreetMap", so the tiles are almost certainly Protomaps basemap extracts (PMTiles, OSM data, up to zoom 15). Nothing shows routing, a place search on the map, terrain, or contours.
- **Digital edition.** Stripe checkout, a license key by email, a desktop installer with module presets and sizes, resumable downloads, a 14-day download window. The content is plain files with no copy protection; the key only gates downloads, and refunds revoke it.
- **What it would cost us.** A world overview layer (planet basemap to z8, terrain to z6, a GeoNames gazetteer) is about 0.9 GB and fits today. City-level detail everywhere does not: the planet is 36 GB at z13 and 139.5 GB at z15. North America at z15 is 36 GB. The fit for a 64 GB stick: world overview on every stick, detailed regions as add-on files.
- **Credibility.** Reviews appear only on their own pages (4.8 from 34 on the Drive, 4.9 from 17 on Digital); the same two reviewer names appear on both pages with different quotes. One YouTube video, 2,928 views. No outside reviews found.

## Head to head

| | Prep Stick | Solomon Drive | Solomon Digital |
|---|---|---|---|
| Price | not set | $129; "Buy 2, Get 1 Free" code [1] | $39 one time; credit toward a Drive [2] |
| Storage | 64 GB | 256 GB [1] | your own drive; "full system is 200GB+" [2] |
| Seller | | Solomon Solutions LLC; Minnesota law; "configured and loaded in the USA", hardware made overseas [1][4] | same |
| AI | Qwen3.5 4B and 9B, cited answers | none, by design [2] | none [2] |
| Library | ~67k articles (CDC, FEMA, USDA, Army manuals, WikiMed), optional Full Wikipedia (top 1M articles, full text) | 6,500+ books, 300+ "disciplines", 119 folders; "much of it historical" medical texts; Kiwix wikis [1][2][9] | same library, pick modules [2] |
| Wikipedia | top 1M articles, full text, searched with the library | every article "in summary form" (7M+), shown in Kiwix; size matches Kiwix `wikipedia_en_all_mini` (12 to 13 GB) [2][9][13] | same |
| Other wikis | none | Wikipedia 100, Wikinews, Wikiquote, Wikisource, iFixit, "Core English 1" (from the video) [9] | same |
| Search | hybrid (BM25 plus vectors) across all packs, passage level | "built-in searchable interface"; depth unknown [1] | same |
| Citations | yes, from passages shown to the model | n/a (you read the book) | n/a |
| Own files | yes, searched in chat; not covered by the lock | "Personal Files" folder plus an encrypted folder [1][9] | same |
| Encryption | optional passphrase lock on chats, notes, pins, photos (Argon2id, XChaCha20-Poly1305) | "Encrypt a File" with a password; "256-bit"; cipher unknown [1][9] | "Encryption Tools" module [7] |
| Maps | one topo region (Buncombe County, NC): roads, hillshade, contours, flood zones, shelters, POIs to z13 | "Detailed, interactive map of North America" [1]; street level with building outlines in the video [9] | 15 regions worldwide [2] |
| Map data | own Planetiler build of OSM, USGS 3DEP, FEMA | Protomaps credit on the map [6][9] | same |
| Place search on map | yes (FTS5 gazetteer, chat tool) | unknown (map screen shows zoom buttons only) [6] | unknown |
| Directions | car and foot, turn by turn, one region | none shown or claimed | none |
| Topo, flood, shelters | yes | none shown | none shown |
| OS | Windows, macOS, Linux | Windows, macOS, Linux launcher folders [5][8] | Windows, macOS, Linux installer [2] |
| Install | none | none; macOS and Windows show unsigned-app warnings they tell you to click through [5] | installer, then plug and go [2] |
| Bootable OS | no | Linux partition `SOLOMON_OS` with LibreOffice, Firefox, GIMP, VLC; Secure Boot must be off [5][9] | not stated |
| Phone | paired phones over Wi-Fi, opt-in | raw files through a USB-C adapter; phone app is a waitlist [2][5] | files "open on phones too" [2] |
| Network exposure | loopback only; LAN listener opt-in with pairing | Windows Firewall prompt for "public networks" when the app starts, so it listens beyond loopback [10] | same app |
| Updates | signed offline update files (designed) | "We plan to offer content updates"; no mechanism [1][5] | "Yes (future updates)" in a chart [2] |
| Disclaimer | answers can be wrong, not professional advice | medical section: "A reference library, not a substitute for a doctor"; `DISCLAIMER.txt` on the drive [1][8] | terms: content "may be outdated, inaccurate" [3] |
| Reviews | | 4.8 from 34, on own page only [1] | 4.9 from 17, on own page only [2] |

## What they ship, in detail

- **Software.** Each OS folder ("Start Solomon - Windows Launcher", "Mac Launcher", "Linux Launcher") holds a launcher for a desktop app, "Solomon Drive Interface", publisher "Solomon Solutions" [8][10]. On Windows it runs from `C:\users\<name>\appdata\local\temp\<random>\solomon drive interface.exe` [10], and the video shows a File, Edit, View, Window, Help menu bar [9]. Both fit an Electron portable build, which unpacks itself to the temp folder; not confirmed. Their own help says Macs can take a long time to start "while macOS prepares the app from the drive" [5].
- **Sections** (from the screenshots and video): Home, E-Books, Wikis, Maps, Encryption, Personal Files, Utilities (calculator, notepad, unit converter, timer), Solomon OS guide [6][9].
- **Books.** 119 topic folders in the installer [7], shown as tiles: Aeroplanes, Airships, Archery, Astronomy (3.9 GB), Baking, Beekeeping, Canning, Embalming, Farming, "Farming2", Firearms, "Medical Surgery 1900 1922", "Medical Obstetrics 1900 1922", "Medical Courses US Army", Smithing, Telegraph And Telephone, and more [7][9]. Books open as PDFs in a built-in viewer (example: `radio_for_beginners-1922.pdf`) [9]. Terms say sources are "public-domain and openly licensed ... government publications, Project Gutenberg, Wikisource" [3]. No per-book source list or license file found.
- **Wikis.** A Kiwix library page ("Powered by Kiwix" in the footer) inside the app [9].
- **Maps.** MapLibre-style vector map with "Protomaps © OpenStreetMap" in the corner, light and dark themes, zoom buttons, and an info button [6][9]. The video pans from all of North America to street level in Omaha (arena and park labels, building outlines) [9].
- **Drive layout.** Volume `SOLOMON` with `DISCLAIMER.txt`, `GETTING STARTED.txt`, `Encryption`, `Personal Files`, and the three launcher folders [8], plus a boot partition `SOLOMON_OS` [5].
- **Commerce and tracking.** Stripe Payment Links, license emails through Resend, license keys hashed in Cloudflare KV, PromoteKit affiliate cookies, Meta pixel (sends hashed email, name, phone and address on purchase), Google Analytics, Microsoft Clarity session replay [4].

## Worldwide maps: how they did it and what it would take us

### How they did it

- **Data:** Protomaps. The map credit reads "Protomaps © OpenStreetMap" [6], and the style (muted grays, green parks, POI icons in circles) matches the Protomaps basemap. Protomaps publishes a free daily planet build as one PMTiles file, OSM data under ODbL, zoom 0 to 15 [11]. The 2026-11-16 build is 139,535,414,652 bytes (139.5 GB) [12].
- **Regions:** 15 named regions for Digital: North America, South America, United Kingdom and Ireland, Western Europe, Central and Eastern Europe, Nordic and Baltic, Southern Europe, Africa, Middle East, Russia and Central Asia, South Asia, East Asia, Southeast Asia, Australia, New Zealand [2]. Cutting a region from the planet file is one command (`pmtiles extract --bbox` or `--region`) [11]. That they used it is my inference; the method is not stated.
- **Zoom:** street level with building outlines [6][9], so likely the full z15. North America at z15 is 36 GB (measured below), which fits their 256 GB Drive with room for the books. Their "200GB+" full system is consistent with all 15 regions at z15 plus the books and Wikipedia, but they do not list per-region sizes.
- **Not shown or claimed:** routing or directions, a map place search, terrain, contours, hillshade, overlays. Unknown, not proven absent.
- **Not used:** no sign of OpenMapTiles, MBTiles, Organic Maps, or OsmAnd data. The maps are not in Kiwix.

### Measured sizes

Protomaps planet build 2026-11-16 (`https://build.protomaps.com/20261116.pmtiles`), `pmtiles extract --dry-run`:

| Extract | Size |
|---|---|
| Planet z0 to z6 | 45 MB |
| Planet z0 to z8 | 561 MB |
| Planet z0 to z10 | 3.8 GB |
| Planet z0 to z11 | 8.1 GB |
| Planet z0 to z12 | 18 GB |
| Planet z0 to z13 | 36 GB |
| Planet z0 to z14 | 69 GB |
| Planet z0 to z15 (whole file) | 139.5 GB |
| North America z15 (bbox -170,5,-50,84) | 36 GB |
| North America z13 | 9.1 GB |
| Contiguous US z15 | 19 GB |
| Contiguous US z13 | 4.3 GB |
| Contiguous US z11 to z13 only (on top of a world layer) | 3.9 GB |
| Southeast US z15 (bbox -91.7,24.4,-75.4,39.5) | 4.6 GB |
| North Carolina z15 | 796 MB |
| Buncombe County z15 (our dev region bbox) | 21 MB (our own z13 basemap: 5.4 MB) |
| Western Europe z15 (bbox -11,35,20,60) | 30 GB |
| Europe z13 (bbox -25,34,45,72) | 13 GB |

Terrain: Mapterhorn planet (`https://download.mapterhorn.com/planet.pmtiles`, Terrarium encoding in WebP, z0 to z12, 355.6 GB) [14][15]:

| Extract | Size |
|---|---|
| Planet z0 to z6 | 278 MB |
| Planet z0 to z7 | 948 MB |
| Planet z0 to z8 | 3.2 GB |
| Planet z0 to z10 | 32 GB |
| Contiguous US z0 to z10 | 1.6 GB |
| Contiguous US z0 to z11 | 4.7 GB |
| Contiguous US z0 to z12 | 19 GB |

Gazetteer: GeoNames `cities500.zip` (about 185,000 places with population over 500, CC BY 4.0) is 13.9 MB zipped; `allCountries.zip` (all names) is 423 MB zipped [16]. As an FTS5 file, cities500 should be tens of MB (my estimate, not built).

Routing: our North Carolina road graph is 219 MB from a 431 MB Geofabrik extract (`docs/maps.md`). Scaling by extract size (my estimate; extracts also hold buildings, so it overstates dense areas): US extract 12.3 GB gives about 6 GB of graph, North America 19.6 GB about 10 GB, the planet 95.8 GB about 49 GB [17]. `fast_paths` holds the whole graph in memory, so anything past one or two states does not fit an 8 GB laptop. OSRM needs about 130 GB of RAM to serve the planet car profile [18]. Worldwide routing is not practical on a stick, and Solomon does not offer it.

### What fits on a 64 GB stick

With the Full Wikipedia pack, a stick uses about 40.1 GB and has 23.9 GB left (`docs/plans/2026-11-14-competitive-features.md`, H4). The v1 plan budgets 3 to 7 GB for maps.

| Option | Contents | Size | Fits? |
|---|---|---|---|
| A. World overview | planet basemap z0 to z8, terrain z0 to z6, GeoNames cities500 gazetteer | about 0.9 GB | yes, on every stick |
| B. World towns and main roads | planet basemap z0 to z10, terrain z0 to z7, cities500 | about 4.8 GB | yes, inside the map budget |
| C. A plus home country | A, plus contiguous US z11 to z13 basemap (3.9 GB), plus our topo packs per state | about 5 to 9 GB | yes with the Full pack, tight with both models |
| D. North America street level | North America z15 | 36 GB | no |
| E. Downloadable regions | A or B on the stick; region add-on files (`PrepStick-addon-map-<region>`, already in the updater plan) at z13 to z15, for bigger sticks or a Digital edition | 0.8 GB (a state) to 36 GB (a continent) each | user's choice |

My recommendation is A on every stick, our own topo pack for the buyer's area, and E for anything more. B is the fallback if users want towns everywhere without add-ons.

### Work for us (my estimate: 1 to 2 weeks of focused work)

1. `map-build world`: `pmtiles extract` from a pinned Protomaps build (date plus BLAKE3 hash from the build list [12]) and a pinned Mapterhorn file, so builds repeat. No Planetiler run needed.
2. UI style: our basemap layer names (`earth`, `water`, `landcover`, `landuse`, `roads`, `places`, `pois`) are close to the Protomaps schema, but kinds and attributes differ. Either style the world file with the Protomaps style (BSD) under our regional layers, or add a second source to `ui/src/lib/mapstyle.ts` that draws only where no region exists.
3. Labels: our glyphs cover only the Latin ranges (0-255, 256-511, 8192-8447, `docs/maps.md`). World labels need Cyrillic, Greek, Arabic, CJK and more, or a rule to show `name:en` only. Full Noto glyph sets add tens of MB.
4. Elevation: Mapterhorn is Terrarium, our Terrain-RGB readers (cursor elevation, "Ask about this spot") need a second decoder. MapLibre's `raster-dem` takes `encoding: "terrarium"`.
5. Gazetteer: a world FTS5 file from GeoNames, merged into `find_place` results after regional matches.
6. Tools and UI outside a region: "Ask about this spot", flood zones, and directions must say plainly when a spot has no regional pack.
7. Credits: Protomaps and OSM (ODbL), Mapterhorn attribution and its sources [15], GeoNames (CC BY 4.0). A decision record for each source and for the map budget change.

## Digital edition

### How Solomon does it

- **Price and pitch.** $39 versus $129 for the Drive. "The library is the same"; Digital adds worldwide map regions; buyers can credit Digital toward a Drive later [2].
- **Purchase.** Stripe checkout. The license key and download links arrive by email (Resend) [4].
- **Installer.** A desktop installer for Windows, macOS, and Linux. Modules: Core Platform (405 MB), Wikis and Reference (12 GB for 1 of 5), Offline Maps, Books Library (119 items with presets Compact, Standard, Expanded, Complete), Encryption Tools. It shows the total and the free space needed and counts what is already installed [7]. Downloads resume after an interruption, and the installer checks that everything copied correctly [2].
- **Licensing.** The installer sends the email and key to their license service over TLS; keys are stored hashed in Cloudflare KV with the purchase date, the download window, and revocation status [4]. One license per purchase, tied to the email; no sharing [3].
- **Copy protection: none on content.** A 14-day download window; after that, re-downloads stop but installed content keeps working forever. A refund or chargeback revokes the key, which stops downloads only; nothing is removed from the device [2][3][19]. Refunds may be refused when "substantial Content has already been downloaded" [19]. Content is "standard file formats" (PDFs, ebooks, maps) that open without the app [2]. The protection is the EULA, the key, and the download window.
- **Offline after install.** The viewer "does not transmit your reading or usage back to us"; the installer keeps local logs [4].

### What a Prep Stick digital edition would look like

Our design already has most parts: a full update file holds every file of every required component and brings any stick to its version; the new launcher does the work; applying skips files whose hash matches (`docs/plans/2026-11-15-stick-updater.md`). An empty USB stick is a Repair with nothing on it.

1. **Download page.** After purchase, the buyer gets expiring links to: a small "Prep Stick Maker" download (the launchers for each OS), `PrepStick-<version>.prepstick-update` (4 to 6 GB), and optional add-ons (Large model about 6.6 GB, Full Wikipedia about 23 GB, map regions). The website does the gating with signed URLs; the stick never goes online and the app never checks a license, which keeps the updater's "no license keys" rule for the stick.
2. **Install.** The buyer runs the launcher from the download with a new `--install --stick-root <drive>` mode (new launcher code, not the frozen part). It checks the target, writes the stick layout through the same journal as an update, writes `VERSION` and `SHA256SUMS`, and copies the launchers to the stick root. The stick then works like a bought one and takes the same update files.
3. **Target checks.** exFAT, NTFS, or APFS only. Refuse FAT32 with plain steps to reformat: the 9B model (5.3 GB) and index files are over FAT32's 4 GB file limit, and many sticks ship as FAT32. Check free space against `min_stick_bytes` from the header.
4. **Resumable downloads.** Serve files with HTTP range support; the chunked format already finds a bad chunk at its position, so a partial file can be finished, not restarted.
5. **Signing becomes required.** Files from a browser carry macOS quarantine and the Windows mark of the web, so unsigned launchers hit harder warnings than when run from a stick. Solomon ships unsigned and teaches users to click through [5]. We need the Apple Developer ID ($99 a year, open in `docs/plans/2026-11-05-prep-stick-v1.md`) and a Windows code signing certificate before a digital edition.
6. **Copying.** The update file only opens with a launcher, but the launcher is in the same download, so a buyer can share both. Options: (a) accept it, like Solomon; the content is public domain, CC, and Apache 2.0 anyway, and what we sell is the packaging, testing, and updates; (b) a per-buyer `license.json` beside the download, signed by a separate online key, shown in About as "Licensed to j***@example.com" (a deterrent only). A per-buyer marker inside the update header would need per-buyer signing, which conflicts with keeping signing keys offline (D1 in the updater plan). I recommend (a), with (b) only if sharing shows up.
7. **Price.** Solomon prices Digital at 30% of the Drive. Our price is not set (`docs/plans/2026-11-05-prep-stick-v1.md`).

## Gaps they solved that we haven't

1. **Worldwide maps.** 15 regions in Digital, all of North America at street level on the Drive. We have one county.
2. **Digital edition.** Instant delivery, a module picker with presets and sizes, resumable downloads, and an upgrade path to hardware.
3. **Encrypted personal files.** Any file (IDs, insurance, deeds, family plans) in a password folder. Our lock leaves uploaded documents out, by decision (`docs/decisions/2026-11-14-encrypted-chats-and-notes.md`), and we have no file vault.
4. **Content readable without the app.** PDFs and ebooks open on a phone through a USB-C adapter or on a computer where the app will not run. Our library lives in SQLite indexes, and sticks ship without the pack markdown, so with no working launcher there is nothing to read.
5. **Long-term self-reliance books.** Trades, farming, livestock, food preservation, machinery: 6,500+ books in 119 topics. Our library centers on emergencies.
6. **Bootable OS** for a computer whose own system will not start (Secure Boot off).
7. **Small tools.** Unit converter, timer, calculator.
8. **Commerce.** Two tiers, a credit from Digital to Drive, buy 2 get 1, an affiliate program, and an FAQ that answers "Isn't all of this free somewhere else?" directly [2].

## Where we're ahead

- **Answers.** Cited chat over the library, a safety eval, and a general-answer warning. Their pitch is that AI makes things up; our answer is that every claim points to a passage the user can open.
- **Modern medical sources.** CDC, MedlinePlus, WikiMed versus "Medical Surgery 1900 1922" and similar [9].
- **Maps that do things.** Directions by car and on foot, place search, topo (hillshade, contours), FEMA flood zones and shelters, ruler, pins, "Ask about this spot". Their maps pan and zoom.
- **Network exposure.** We bind loopback; their app triggers a Windows Firewall prompt with "Public networks" ticked [10]. Our LAN mode is opt-in with pairing.
- **Updates.** Signed, encrypted, any-version-to-newest update files are designed. They "plan to offer content updates" [1].
- **Hardware cost.** 64 GB versus 256 GB.
- **Phone, voice, photos.** Paired phone access, voice input, photo reading (gated by the vision eval). They have a phone app waitlist.
- **Privacy of the store.** Their site sends hashed email, name, phone and address to Meta on purchase and records sessions with Clarity [4]. A store with no ad pixels is a real difference for this audience, if we choose it.

## Recommendations, ranked by value against effort

| # | Idea | Value | Effort | Notes |
|---|---|---|---|---|
| I1 | **Answer "AI makes things up"** in the product page and first-run screen | high | low | Show a cited answer with "View original page"; name the safety eval; say what the library does not cover. Copy only, no medical claims. |
| I2 | **World overview map** (planet z0 to z8, terrain z0 to z6, GeoNames cities500) | high | medium | About 0.9 GB. Needs Latin-only or extra glyphs, a Terrarium decoder, a world gazetteer, and clear "no detailed map here" states. |
| I3 | **Encrypted file vault** under the existing passphrase lock | medium-high | low-medium | Seal whole files (same XChaCha20-Poly1305 and data key); not searchable, unlike documents. Fills the documented gap for private papers. |
| I4 | **No-app fallback folder** | medium | low | Quick cards and a short set of key manuals as plain HTML or PDF at the stick root, readable on a phone or a locked-down computer. |
| I5 | **Map region add-ons** | high | medium | Protomaps extracts per region (z13 to z15) as `PrepStick-addon-map-<region>` files, our topo pipeline for US states. The add-on path already exists in the updater plan. |
| I6 | **Digital edition (Prep Stick Maker)** | high | medium-high | `--install` onto an empty exFAT stick from a full update file; gated, resumable downloads; filesystem checks. Depends on I7. |
| I7 | **Code signing and notarization** | medium (high once I6 ships) | low-medium | Apple Developer ID and a Windows certificate. Also helps the stick itself. |
| I8 | **Self-reliance book packs** | medium | medium | Pre-1931 US public-domain trades, farming, food preservation (Project Gutenberg, government publications), each source and license recorded. Leave out old medical texts. |
| I9 | **Pricing tiers** | medium | business decision | A digital tier near 30% of the stick price, credit toward a stick, no ad pixels on the store. |
| I10 | **Unit converter and timer** | low | low | Small, offline, no claims. |
| I11 | **Bootable Linux partition** | low-medium | high | Breaks the single exFAT partition layout, needs Secure Boot off, and adds a second OS to maintain. Not now. |

Do not copy: 100-year-old medical texts as reference, an app that listens on all interfaces, unsigned launchers with click-through instructions, ad pixels that send hashed personal data.

Also found: Trove, a "256 GB Offline AI Survival Drive" listed as "Coming to Kickstarter" (https://trove-website.pages.dev/). Not researched.

## Sources

1. Solomon Drive product page and its FAQ: https://go.solomonsurvivaltech.com/product/solomon-drive-256gb/
2. Solomon Digital page and its FAQ: https://go.solomonsurvivaltech.com/digital/
3. Terms of Service and EULA (effective 2026-09-14): https://go.solomonsurvivaltech.com/terms
4. Privacy policy (effective 2026-10-20): https://go.solomonsurvivaltech.com/privacy
5. Getting started and troubleshooting (answers in the page's script bundle): https://go.solomonsurvivaltech.com/getting-started
6. Map screenshot: https://go.solomonsurvivaltech.com/images/digital-library-map.webp
7. Installer screenshot: https://go.solomonsurvivaltech.com/images/digital-installer-modules.webp
8. Drive folder screenshot: https://go.solomonsurvivaltech.com/images/getting-started/step2-find-folder.webp
9. "Solomon Drive Interface Demo", 72 s, published 2025-08-25: https://www.youtube.com/watch?v=Q158uCqXdd4
10. Windows Firewall screenshot: https://go.solomonsurvivaltech.com/images/getting-started/troubleshoot-windows-firewall.PNG
11. Protomaps basemap downloads: https://docs.protomaps.com/basemaps/downloads
12. Protomaps build list with sizes and hashes: https://build-metadata.protomaps.dev/builds.json
13. Kiwix Wikipedia ZIM files: https://download.kiwix.org/zim/wikipedia/
14. Mapterhorn planet file (header read with `pmtiles show`): https://download.mapterhorn.com/planet.pmtiles
15. Mapterhorn on Protomaps blog: https://protomaps.com/blog/mapterhorn-terrain/ and attribution: https://mapterhorn.com/attribution
16. GeoNames dump and license: https://download.geonames.org/export/dump/readme.txt
17. Geofabrik extracts (sizes from HTTP headers): https://download.geofabrik.de/north-america/us-latest.osm.pbf, https://download.geofabrik.de/north-america-latest.osm.pbf, and the OSM planet https://planet.openstreetmap.org/pbf/
18. OSRM disk and memory requirements: https://github.com/Project-OSRM/osrm-backend/wiki/Disk-and-Memory-Requirements
19. Refund policy: https://go.solomonsurvivaltech.com/refunds
