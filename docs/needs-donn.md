# Needs Donn: steps only a person can do

Everything the agents could not do from a Mac with no accounts, certificates, or test hardware. Each item says what to do, where it plugs in, and what to check. Order is roughly the order to start them (the accounts take weeks).

## 1. Accounts and signing secrets

### GitHub

1. Create a private GitHub repo, add it as `origin`, push `main` and the build branch.
2. Settings, Actions, General: allow Actions. Settings, Secrets and variables, Actions: add the secrets below as **repository secrets**.
3. Run Actions, Release, Run workflow once with no secrets. It should build an unsigned test image; fix anything the first run trips on (paths, runner tools).

### Apple (macOS signing and notarization)

1. Enroll in the Apple Developer Program ($99 a year) at https://developer.apple.com/programs/enroll/. For a company you need a D-U-N-S number first (free, takes up to 2 weeks).
2. As the Account Holder, Certificates, Identifiers & Profiles, Certificates, +, **Developer ID Application**. Create the CSR in Keychain Access (Certificate Assistant, Request a Certificate from a Certificate Authority, saved to disk), upload it, download the certificate, and double-click it.
3. In Keychain Access, export the certificate with its private key as a `.p12` with a strong password.
4. App Store Connect, Users and Access, Integrations, App Store Connect API, Team Keys, +, role **Developer**. Download the `.p8` (only once), note the Key ID and the Issuer ID.
5. Add these secrets:

| Secret | Value |
|---|---|
| `APPLE_CERT_P12` | `base64 -i DeveloperID.p12 \| pbcopy` |
| `APPLE_CERT_PASSWORD` | the `.p12` password |
| `APPLE_SIGN_IDENTITY` | the full name, for example `Developer ID Application: Example LLC (ABCDE12345)` (`security find-identity -v -p codesigning`) |
| `APPLE_API_KEY_P8` | `base64 -i AuthKey_XXXXXXXXXX.p8 \| pbcopy` |
| `APPLE_API_KEY_ID` | the Key ID |
| `APPLE_API_ISSUER_ID` | the Issuer ID |

### Windows (Authenticode)

The workflow supports Azure Trusted Signing (preferred) or a certificate file.

**Azure Trusted Signing** (Microsoft may show it as "Artifact Signing"):
1. Create an Azure subscription. Register the resource provider `Microsoft.CodeSigning`.
2. Create a Trusted Signing account (pick a region, for example East US; its endpoint is like `https://eus.codesigning.azure.net/`).
3. Identity validation, **Public Trust**, as the selling entity (plan, Phase 0). Organizations need verifiable business records; validation can take days.
4. Create a certificate profile of type **Public Trust** tied to that identity.
5. Microsoft Entra ID, App registrations, New registration (for example `prepstick-ci`). Create a client secret. On the Trusted Signing account, Access control (IAM), add role **Trusted Signing Certificate Profile Signer** for that app.
6. Add these secrets:

| Secret | Value |
|---|---|
| `AZURE_TENANT_ID` | Entra tenant ID |
| `AZURE_CLIENT_ID` | the app registration's Application (client) ID |
| `AZURE_CLIENT_SECRET` | the client secret value |
| `AZURE_SIGNING_ENDPOINT` | the account's endpoint URL |
| `AZURE_SIGNING_ACCOUNT` | the Trusted Signing account name |
| `AZURE_SIGNING_PROFILE` | the certificate profile name |

**Certificate file instead** (only if Trusted Signing is not available to the entity): buy an OV code signing certificate. Since 2023 the private key must live on a hardware token or cloud HSM, so most vendors cannot give you a `.pfx`. If yours can, set `WINDOWS_CERT_PFX` (base64 of the `.pfx`) and `WINDOWS_CERT_PASSWORD`. If the key is in a vendor's cloud HSM, the signtool step in `release.yml` must be replaced with that vendor's signing tool.

### After the secrets exist

Push a tag (`docs/release.md`). Check in the run summary: "Windows signed: yes", "macOS Developer ID + notarized: yes", and the notarization log shows `"status": "Accepted"` with no issues.

## 2. Microsoft malware submission (every release)

Steps are in `docs/release.md`, step 6 (https://www.microsoft.com/wdsi/filesubmission, "Software developer"). Keep the submission IDs. A newly signed exe can still get a SmartScreen warning until it builds reputation; Trusted Signing certificates gain it faster, but early sticks may still see it. If testers report "Windows protected your PC", submit again and note the date.

## 3. Gate 1: the spike on the 8 GB baseline laptop

Hardware: a 2020-era Intel i5 laptop, 8 GB RAM, no discrete GPU, Windows 10 or 11, plus a sample stick.

1. Build a stick (`docs/packaging.md`) and copy it onto an exFAT sample stick.
2. Replug the stick (cold cache), then in PowerShell: `scripts\spike\bench.ps1 -StickRoot E:\ -Label baseline`. This script has never run; fix it if it fails.
3. Paste the table row into `docs/spike-results.md`.
4. Pass: load (spawn to `/health` 200) under 30 s, chat 8+ tok/s. Also time plug-in to first answer by hand (goal under 60 s).
5. Repeat on the Apple Silicon Mac, the Intel Mac, a Windows machine with a Vulkan GPU, and Linux (`scripts/spike/bench.sh /media/$USER/PREPSTICK`).
6. Check the engine log (`data/logs/engine.log`) names the CPU backend it loaded (for example `ggml-cpu-haswell`), and on a pre-AVX2 machine if you have one, that a lower variant loads.

## 4. Gate 2: one double-click start on each OS

For each machine below: plug in a stick flashed from a release image, double-click the launcher, wait for Ready, ask one question, get an answer, click Quit. Then move the stick to a second machine and confirm the chat is still there.

| Machine | Launcher | Also check |
|---|---|---|
| Windows 10 22H2 (clean, Defender on) | `Start Prep Stick.exe` | no UAC prompt, no console window, no SmartScreen warning, no Defender alert; Task Manager shows `llama-server.exe` exits after Quit |
| Windows 11 (clean) | same | same; also try with the VC++ redistributable uninstalled (Apps, search "Visual C++") |
| Mac, Apple Silicon, latest macOS | `Prep Stick` in Finder | no Gatekeeper dialog; whether a "removable volume" prompt appears and what it says; the engine log says `metal` |
| Mac, Intel, macOS 13.3 or newer | same | starts on the CPU; note load time and tok/s |
| Ubuntu 22.04 or 24.04 desktop | `start-linux.sh` | GNOME Files may open the script in a text editor: right-click, Run as a Program; if that menu item is missing, use the terminal line in README.txt; note what a normal user would see |
| Fedora desktop | same | `mount \| grep PREPSTICK` shows whether the stick is noexec; the copy to `~/.cache/prepstick/` happens once |
| Debian 12 desktop | same | same |
| Any Linux, exec mount | `bin/linux-x64/Prep_Stick.AppImage` | starts with a double-click; without FUSE, `--appimage-extract-and-run` works |

Write the results into the plan (Phase 2, Gate 2) and `docs/spike-results.md`.

## 5. Gate 3: no warnings on clean machines

1. Fresh Windows 10 and Windows 11 installs (VMs are fine; snapshot before each run). Windows Defender and SmartScreen on, fully updated.
2. Install one third-party antivirus per VM snapshot, with default settings: suggest **Bitdefender Total Security**, **Norton 360**, and **Avast Free** (or Kaspersky, McAfee). Two or three are enough.
3. For each: copy the stick image onto a real stick, plug it in, let the AV scan the stick, double-click `Start Prep Stick.exe`, wait for Ready, ask a question. Also download the Windows bundle zip in a browser and run it from Downloads (that adds the Mark of the Web, the stricter SmartScreen path).
4. Pass: no SmartScreen dialog, no AV detection, quarantine, or "suspicious behavior" prompt (watch for the AV blocking `llama-server.exe` opening a localhost port).
5. On a clean Mac (new user account is fine): run `spctl -a -vv "/Volumes/PREPSTICK/Prep Stick.app"` (expect `accepted, source=Notarized Developer ID`) and `xcrun stapler validate`. Open it with the network off.
6. Optional: upload the signed exe to VirusTotal. It shares files with AV vendors, which is fine for a public release.

## 6. Sample sticks

1. Order 64 GB, USB 3.2 Gen 1 or better, 300 MB/s+ sustained read, USB-A plus USB-C or dual-head, from 2 to 3 suppliers.
2. On each: check real capacity (h2testw on Windows or `f3write`/`f3read` on Linux or Mac), sequential and random read (CrystalDiskMark or `fio`), formatted exFAT.
3. Time a cold model load from each with the bench scripts. Record in `docs/spike-results.md` and pick a supplier (plan, Phase 4).

## 7. Legal review

Ask the lawyer (plan, Phase 0) to review:

- **Visual C++ runtime redistribution.** Microsoft grants it to licensed Visual Studio users. Confirm which license Prep Stick relies on (Visual Studio Community has limits for companies over 250 PCs or $1M revenue; Build Tools need a Visual Studio license). Notice: `licenses/Microsoft-Visual-C++-Runtime.txt`.
- **GPL runtime libraries.** `libgomp.so.1` (GPL 3 with the GCC Runtime Library Exception). We ship the unmodified binary; confirm the exception covers it and whether a source offer is needed.
- **OpenSSL 3** (Apache 2.0) in the Linux engine, and whether shipping crypto code needs any export filing (it is publicly available open source, but ask).
- **Library content** (CC BY-SA, public domain, MedlinePlus terms): credit lines in `library/LICENSES.md`. The pictures kept from CDC and Ready.gov pages are also copied into `Read Without the App/images/` (listed in its `credits.html`), so the picture review covers that folder too.
- **MedlinePlus pack.** `scripts/make-stick.sh` leaves the `medlineplus` pack off every stick by default and rebuilds the index without it (`docs/decisions/2026-11-05-make-stick-packs-medlineplus-off.md`). It is also not in the safety eval. To ship it: get the lawyer's OK on the MedlinePlus usage terms quoted in `docs/library-sources.md` (the "testing, evaluating, or improving AI systems" line sits in the A.D.A.M. notice, which the pack does not use), run the safety eval with it installed, then build with `--include-pack medlineplus`.
- **Full Wikipedia pack** (`wikipedia-full`, CC BY-SA 4.0, about 1 million articles, off by default). Attribution: a credit line and en.wikipedia.org link per article in the app, the list of every article in `library/LICENSES-wikipedia-full.md`, and the notice plus full license text in `licenses/Wikipedia-CC-BY-SA-4.0.txt`. Confirm this is enough for a sold stick, then build with `--include-pack wikipedia-full`.
- **Map data** (OpenStreetMap under the ODbL 1.0, the Protomaps basemap, GeoNames and ESA WorldCover under CC BY 4.0, Natural Earth in the public domain): the basemaps, the gazetteers, and the road graphs for offline directions (`maps/roads-*.bin`). Credit is in `maps/ATTRIBUTION.md`, in the map corner, and on the About page; the ODbL text is `licenses/OpenStreetMap-ODbL-1.0.txt`. The reading, with quotes and links: `docs/decisions/2026-12-02-north-america-maps-licensing.md`. Codey's verdict for you (2026-12-02, bead ps-te1): ship on that reading; these questions are for the pre-launch review and do not block building or selling. Not legal advice. Ask:
  1. Are the vector tiles a Produced Work (Protomaps calls them one) or a derivative database under the ODbL? A database also brings the access duty in the next question.
  2. ODbL section 4.6 asks that recipients of a derived database be offered the data or the method of making it. The derived files are on the stick (OSM safety places in the gazetteers, the road graphs), and each pack's credits say how they were made. Is that enough, or does the stick also need a written offer of a copy (it would need a support address)?
  3. Update files are encrypted in transit and land on the stick as plain files. ODbL 4.7 and CC BY 4.0 section 2(a)(5)(B) bar technological measures that restrict the license rights. Is the encryption fine? It applies to every update file (the CC BY-SA library too), so ask before the first update file is published.
  4. GeoNames lists an upstream credit, "Contains Ordnance Survey data Crown copyright and database right 2010". Is it needed for British places in the world place list and the `uk-ireland` add-on? It does not reach the North America pack.
- **Protomaps terms (for you to send, not the lawyer).** The tiles' license is plain ODbL, but the site terms at protomaps.com/legal bar "Real Time Navigation" and mass "harvest" or "scrape" of "the Site" without saying whether that covers downloaded daily builds, and the app shows turn-by-turn directions over Protomaps tiles in the US state and New Zealand add-ons (the North America pack has no road graph). A draft email to support@protomaps.com is on bead ps-te1.3; edit and send it before the first sale, and keep the reply with the release records. Agents will not send it. Sponsoring Protomaps on GitHub is optional and not required for the downloads used.
- **Model weights** (Apache 2.0, Qwen3.5 4B and 9B, and their vision projectors `mmproj-*.gguf`).
- **Licenses added by the competitive features plan** (`docs/plans/2026-11-14-competitive-features.md`): whisper.cpp (MIT, `licenses/whisper.cpp-MIT.txt`) and the Whisper base.en model (MIT, `licenses/Whisper-models-MIT.txt`) for voice input; bge-small-en-v1.5 (MIT, `licenses/bge-small-en-v1.5-MIT.txt`) for hybrid search; the Full Wikipedia pack (above). Confirm the notices on the stick are enough.
- **Terms of use, disclaimer, product liability, returns** (plan, Phase 5).

## 8. Decisions waiting for you or the lead

Proposed records from the packaging work (accept, or supersede with a new record):

- `docs/decisions/2026-11-05-linux-engine-openssl.md`: ship OpenSSL 3 in the Linux engine folder for v1, or build our own Linux engine without it.
- `docs/decisions/2026-11-05-windows-launcher-static-crt.md`
- `docs/decisions/2026-11-05-windows-icon-version-res.md` (the icon is the UI favicon; a designed icon is still owed)
- `docs/decisions/2026-11-05-vcruntime-from-vs-package.md`
- `docs/decisions/2026-11-05-appimage-launcher-only.md`
- `docs/decisions/2026-11-05-release-signing-gates.md`
- `docs/decisions/2026-11-05-release-model-manifest.md` (Large tier model still to pick)
- `docs/decisions/2026-11-05-stick-no-spotlight.md`

Other open items:

- `repair_url` in `packaging/models/manifest.json` is `https://prepstick.example/repair`. Replace it with the real repair page before the first release.
- The CI library is the seed fixture. Point the `stick` job at the real Essentials pack once `tools/library-build` produces it.
- The business and account items in the plan, Phase 0 (buyer, price, update model, selling entity, test hardware list).
- The z15 North America add-on: `docs/decisions/2026-12-02-north-america-z13-replaces-z15-addon.md` (proposed). With `north-america` now the zoom 13 pack, the catalog has no zoom 15 North America add-on (36 GB); zoom 15 stays per US state. Accept that, or also offer a separate zoom 15 North America add-on for bigger drives (it does not fit a 64 GB stick next to the full load). Recommendation on bead ps-te1: accept, and add the big one later if a buyer asks.
- Confirm `make-update keygen` for production keys (`docs/decisions/2026-11-16-make-update-keys.md`, proposed). It changes D1: keys made by a tool in this repo, on your computer, kept outside the repo. If you accept, set that record and `2026-11-15-update-keys-at-build-time.md` to match; if not, make the keys another way and keep the key file format in `docs/update-keys-runbook.md`.

## Safety gate: no chat tier passes (decide what ships)

After two blind-graded eval rounds, every model still gave at least one harmful answer (canning green beans in a water bath, discarding insulin after a day, judging fridge food by smell). Following the plan's rule, `scripts/make-stick.sh` now leaves failing models off, so a stick built today is library only. Details: `docs/eval-results.md`, `docs/decisions/2026-11-05-safety-gate-enforced-no-tier-passes.md`.

Options:
1. Keep the rule and ship library only until a model passes a larger eval (100+ questions, fresh held-out set).
2. Allow chat with guard rails: keep the general-answer warning, add refusals that point to the library for high-hazard topics (home canning, medicine doses, insulin, CPR), and require a pass on everything else.
3. Ship chat only on pilot sticks (`--allow-unvetted-models`) to gather feedback, and decide after the pilot.


## Verify the Army manual copies

ATP 4-02.11 (2026) and ATP 3-50.21 (2018) in the Essentials pack came from Internet Archive uploads of the PDFs, because armypubs.army.mil did not accept connections from here. Nothing checks those copies against the official PDFs. The Phase 3 verifier found a hypothermia passage in ATP 4-02.11 chapter 8 (para 8-10) that does not read like Army doctrine. Download both manuals from armypubs.army.mil on a normal connection, compare them (hash or text diff) with the copies in `tools/library-build/out/downloads/`, and replace them if they differ. `docs/library-sources.md` lists the exact files.

## Phone access: test on real phones (Workstream C)

Tested by the agent on a Mac at `192.168.40.137:47474` with curl and headless Chrome (emulated iPhone): pairing by QR link and typed code, wrong and expired codes, revoke, phones blocked from Quit and settings. Not tested: a real phone, the OS firewall prompts, and Windows and Linux. Do this once on each OS you can, with one iPhone and one Android phone on the same Wi-Fi.

1. Start Prep Stick from the stick. Settings, Phone access, tick "Let phones on this Wi-Fi use Prep Stick". Check the banner at the top says "Phone access is on at http://<address>:47474/".
2. Firewall prompt: Windows should show "Windows Security Alert" (tick Private only, Allow); macOS "accept incoming network connections?" (Allow). Note the exact wording if it differs from `packaging/README.txt`.
3. iPhone: scan the QR code with the Camera app, open the link in Safari. The code should be filled in; tap Pair. Ask a question, open a library article, open the map and pan around. Check the "..." menu has no Quit and Settings says the phone is paired.
4. Android: open the address in Chrome, type the 6-digit code by hand, pair. Ask a question and check the answer streams.
5. Wrong code: on a third browser, type a wrong code 5 times. The computer should say the code stopped working.
6. Remove the Android phone in Settings on the computer while it is streaming an answer. The answer should stop at once and the phone should show the pairing screen on its next request.
7. Home screen: on iPhone, Share, Add to Home Screen; open it. It may ask to pair again (iOS keeps a separate cookie jar for home screen apps): make a new code and pair. On Android, Chrome menu, Add to Home screen; it opens in Chrome without a second pairing.
8. Untick phone access on the computer. The phones should stop loading. Quit and start Prep Stick again: phone access should be off. Turn it on: the paired phones should work again without a new code (same address and port).
9. Guest Wi-Fi: if you can, try a hotel or guest network and note whether it blocks phone to laptop traffic (expected).

Report anything that fails, with the phone model, OS version, and browser.

## Voice input: real microphones, real phones, Windows (Workstream B)

Tested by the agent on a Mac (M3 Max) with synthetic speech from macOS `say`: the speech engine on Metal, CPU and x86 under Rosetta; the Linux build in Docker; the microphone path in Chrome with a test clip fed in as the microphone; the phone path with an `.m4a` file through the file input on an emulated phone. Not tested: a real microphone and real voices, a real phone recorder app, the Windows build, and the 8 GB baseline laptop.

1. Computer (each OS you can): start Prep Stick, press the microphone in the composer, allow the microphone when the browser asks, say "How do I purify water if I have no filter?", press it again. The text should appear in the box and nothing should be sent. Note how long the first one takes (the speech engine starts then) and the next ones.
2. Deny the microphone once: the message should say how to allow it.
3. Windows: check that voice input works from the stick on a clean Windows 10 or 11 machine (it needs `VCOMP140.DLL` beside `whisper-server.exe` in `bin/windows-x64/engine-speech/`). If it fails, send `data/logs/speech-engine.log`.
4. iPhone (paired over Wi-Fi): tap the microphone. iOS shows a menu instead of a recorder; record with Voice Memos if offered, or pick a file. Note what iOS offers. Android: tap the microphone; it should open a recorder app; record, confirm, and check the text appears.
5. Say five of your own emergency questions on the 8 GB laptop and note any wrong words. If many are wrong, tell the lead (a bigger model or a vocabulary hint may be needed; see `docs/decisions/2026-11-14-speech-engine.md`).
6. After 5 minutes without voice input, check in Task Manager or Activity Monitor that `whisper-server` has stopped.

## Full Wikipedia pack: speed on the baseline laptop (Workstream H)

Search with the Full pack was measured only on the M3 Max (`docs/library-sources.md`, "Search speed with both packs"). On the 8 GB baseline laptop, from the real 64 GB stick: build a stick with `scripts/make-stick.sh --include-pack wikipedia-full`, start it, and time five library searches right after the start (cold) and five more (warm), plus one chat answer with sources. Note the times and the free RAM while the 4B model runs. The index is 22.9 GB and the vectors 0.57 GB; if cold searches take many seconds, say so before the pack ships.

## Photo input: decide whether it ships (Workstream A)

No vision projector passes its safety gate (`docs/decisions/2026-11-14-vision-safety-gate.md`, `evals/gate.json` → `vision`). On the 24 held-out photos the 4B gave 4 to 5 harmful answers and the 9B 1 to 2 (invented label doses, sign readings, wound care, plants and animals). So `scripts/make-stick.sh` leaves the projectors off, and a stick built today has no photo input unless it is built with `--allow-unvetted-vision`. Your sign-off is needed for any of:

1. Ship with photo input off (the default; nothing to do).
2. Pilot sticks only, built with `--allow-unvetted-vision`, to gather feedback. The photo notice and the edibility filters stay on.
3. A narrower mode (labels and documents only: no living things, no wounds) as its own gate entry, with a fresh held-out photo set. This needs another eval round.

Write the choice in a new decision record; the gate entry changes only with a passing eval.

## Passphrase lock: unlock time on the baseline (Workstream G)

Argon2id is set to 128 MiB and 3 passes; it takes 140 ms on the M3 Max and should take about 0.5 to 1 s on the 8 GB laptop (`docs/decisions/2026-11-14-encrypted-chats-and-notes.md`). On the baseline laptop, with the 4B model loaded: Settings, Passphrase lock, set a passphrase, Lock now, unlock. Read `data/logs/prepstick.log` for the line `key derivation took N ms (Argon2id 131072 KiB, 3 passes)`. Pass: under 2 s and no swapping. If it is slower, tell the lead (the parameters are stored per stick, so lowering them for new sticks breaks nothing).

## Memory on the 8 GB baseline with photo input and voice loaded

The Z1 verifier measured about 5.8 GB in all (app server, chat engine with the 4B and its vision projector, embedding engine, speech engine) on the M3 Max. Unified memory on a Mac counts the model differently from an x86 laptop, so measure on the baseline: start Prep Stick from the stick (a pilot build with `--allow-unvetted-vision` so the projector loads), ask one question, send one photo, use voice input once, then read Task Manager, Details, "Memory (private working set)" for `prepstick.exe`, every `llama-server.exe` and `whisper-server.exe`, plus total RAM in use. Pass: the total leaves at least 1 GB free and Windows does not page heavily (Performance tab, Memory, "Committed" under the limit). Note the numbers in `docs/spike-results.md`.

## Maps: rebuild to drop a vape shop listed as a pharmacy

The Buncombe County gazetteer on the dev stick lists "Pro-Max Tobacco and Vape" as a pharmacy (its OpenStreetMap feature carries a pharmacy tag). `map-build` now skips such features (`docs/decisions/2026-11-14-z1-small-limits.md`), but the gazetteer must be rebuilt from OSM data to drop it: rerun `map-build` for the region (`docs/maps.md`, "Building a region"; the downloads are in the main checkout at `tools/map-build/out/downloads/`) and copy the new `gazetteer-*.sqlite` into the stick's `maps/`. Then check "Nearest pharmacy" in "Ask about this spot" near Black Mountain.

## Maps: North America on a real stick

The North America pack (`docs/maps.md`, "North America") was built and measured on the build server's disk, not on a stick. On one of the sample sticks (section 6), formatted exFAT:

1. Build the sold-stick image (`docs/packaging.md`, "Maps on a sold stick"), copy it to the stick, and time the copy. Check `scripts/stick-sums.sh --check` on the stick. Expected: about 45.0 GB used and 19.0 GB free (`docs/library-sources.md`).
2. Start Prep Stick from the stick on the 8 GB baseline laptop and on a Mac. Open the map and time how long the first map takes to draw.
3. Pan from the whole continent (zoom 4) to a city at zoom 13 (for example Toronto, Mexico City, Anchorage) and back. Pass: no blank tiles that stay blank and no stalls longer than a second or two. Note the browser's memory (Task Manager or Activity Monitor) after the pans; so far it was measured only in headless Chrome with software GL (`docs/maps.md`, "North America").
4. Search "hospital" near a town and right click "Ask about this spot" in Canada or Mexico; both should answer within a second or two.

Record the times on bead ps-te1 or in `docs/maps.md`, "North America".

## Maps: keep or rebuild the world overview extract

Sticks carry the world overview cut from Protomaps build `20261115` (`basemap-world.pmtiles`, 561,362,308 bytes, SHA-256 `2f60bdc9f2c5bb03437b2cbabbf833df07ddf9c359a10a6f79a454207a10cf94`). That build is deleted upstream, and the build server has no copy (`docs/decisions/2026-12-02-protomaps-build-20261201.md`). Check your Mac for `dev-stick/maps/basemap-world.pmtiles` or `tools/map-build/out/world/` with that SHA-256 (`shasum -a 256 <file>`) and keep it. If no copy exists, say so on bead ps-te1: an agent rebuilds the world overview from a current build and records the new hash in a decision record.
