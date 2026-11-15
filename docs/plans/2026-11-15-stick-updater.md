# Stick updater: spec and plan

Plan created: 2026-11-15
Status: proposed. Needs Donn's answers to "Decisions for Donn" before work starts.
Answers two open items in `docs/plans/2026-11-05-prep-stick-v1.md` Phase 0: "Decide the update delivery" (this spec) and "Decide the update model" (still open, see D3).

## Goal

The user plugs in their Prep Stick, runs **Update Prep Stick**, and the stick is brought to the newest release: launcher binaries, engines, models, library, maps and licenses. Chats, notes, settings and pins in `data/` are kept. Only changed files are downloaded. An update that stops halfway (stick pulled, laptop asleep, network lost) never leaves a stick that won't start.

## Non-goals

- The app never checks for updates. Prep Stick's promise is "the app makes no outbound connections", and that stays true: the updater is a separate program the user runs on purpose.
- No telemetry, accounts, device IDs or crash reports. A request says which release it wants and nothing else.
- No live or background updates. No auto-start.
- No binary diffs (bsdiff and the like) in the first version. Unchanged files are skipped; a changed file is downloaded whole.

## How the user runs it

1. Connect the computer to the internet. Plug in the stick.
2. Double-click the update launcher on the stick:
   - Windows: `Update Prep Stick.exe`
   - macOS: `Update Prep Stick.app`
   - Linux: `update-linux.sh`
3. A page opens in the browser (loopback only, Field Kit look, same as the app). It shows the stick's version, the newest version, what changes, the download size, the space needed and the stick's free space. One orange button: **Update**. If space is short, the screen leads with that instead (see "Space").
4. Progress shows per file and overall. When it ends: "Prep Stick is up to date (1.3.0). You can remove the stick, or start Prep Stick."

Prep Stick must not be running during an update. The updater checks the stick's run lock and asks the user to quit Prep Stick first.

**Offline update (update from file).** The same updater accepts a folder or `.zip` downloaded on another computer: "Update from a file on this computer". It contains the same signed release manifest plus the files, and goes through the same checks. This covers people who won't put the stick in an online computer.

## Versions

- One version for the whole stick: `MAJOR.MINOR.PATCH` (the workspace version in `Cargo.toml`). The stick records it in `VERSION` at the root, next to `SHA256SUMS`.
  - PATCH: fixes, library or map data refresh.
  - MINOR: new features, new or replaced model.
  - MAJOR: a change the updater can't do in place (new partition layout, stick too small). The updater says to get a new stick and does not try.
- Each file has its own SHA-256. The version says which set of files belongs together; the hashes say which files differ.
- Channels: `stable` only at launch. `beta` later for testers, same format.

## Remote layout

A public, read-only bucket behind a custom domain, for example `https://updates.prepstick.<tld>/`:

```
channels/stable.json               small, signed pointer to the newest release
releases/1.3.0/release.json        the release manifest (signed)
releases/1.3.0/release.json.sig    Ed25519 signature
releases/1.3.0/notes.md            plain release notes shown in the updater
objects/sha256/<hh>/<sha256>       every file, named by its hash
```

Files are stored by hash, so a model or map region shared by ten releases is stored once, and the updater never asks for anything by name. Old releases stay so a stick several versions behind can still update straight to the newest.

### `channels/stable.json`

```json
{
  "channel": "stable",
  "version": "1.3.0",
  "released": "2026-12-01",
  "manifest": "releases/1.3.0/release.json",
  "manifest_sha256": "…",
  "min_updater": "1.0.0"
}
```

Signed with the same key (`stable.json.sig`). `min_updater`: if the updater on the stick is older, it first updates only itself (see "Updating the updater").

### `release.json`

```json
{
  "format": 1,
  "version": "1.3.0",
  "min_from": "1.0.0",
  "stick_bytes_min": 64000000000,
  "components": [
    { "id": "core",               "required": true },
    { "id": "model-standard",     "required": true },
    { "id": "model-large",        "required": false },
    { "id": "library-essentials", "required": true },
    { "id": "library-wikipedia-full", "required": false },
    { "id": "maps-us-northeast",  "required": false }
  ],
  "files": [
    { "path": "Start Prep Stick.exe", "sha256": "…", "size": 41234567, "component": "core", "platform": "windows" },
    { "path": "models/Qwen3.5-4B-Q4_K_M.gguf", "sha256": "00fe79…", "size": 2740937888, "component": "model-standard" }
  ],
  "remove": ["models/Qwen3-4B-Q4_K_M.gguf"],
  "model_replacements": { "qwen3.5-4b-q4_k_m": "qwen3.8-4b-q4_k_m" },
  "gates": { "safety_eval": "passed 2026-11-30", "vision": "off" }
}
```

- `files` lists every file the stick should hold for each component, including `models/manifest.json`, `library/index/*`, `SHA256SUMS` and `VERSION`. `data/` is never listed and never touched.
- `component` lets a stick keep only what it has: the updater updates the components already on the stick and offers the optional ones that are missing, with their sizes. A map region the user never had is never downloaded.
- `model_replacements` maps an old model id to the new one, so the user's chosen model in `data/settings.json` still points to a model that exists. The new app does that mapping on first start (it owns `data/`); the updater only writes the release files.
- `remove` lists files from older releases to delete after the update succeeds.

## Trust

- **Signatures, not TLS, decide what is trusted.** An Ed25519 public key is built into the updater. `stable.json` and `release.json` must carry a valid signature from it; every downloaded file must match the SHA-256 in `release.json`. A bad file is deleted and downloaded again (twice), then the update stops with a clear message and the stick is left as it was.
- The private key lives offline (hardware key or an encrypted file Donn holds), not in CI. Signing is a manual release step. A second key is printed and stored away; the updater carries both public keys so a lost key can be rotated with one release.
- macOS and Windows code signing still apply to the binaries in the release, as today in `release.yml`. Files written by our updater don't get the browser's quarantine flag or Mark of the Web, so Gatekeeper and SmartScreen act as they do for the stick's own files.
- HTTPS is used for the downloads so the network can't see which files a stick fetches.

## The network exception

The app rules say nothing makes outbound calls and no TLS crate is in the dependency tree. The updater breaks both, on purpose. The proposal keeps the break small:

- A separate crate and binary, `crates/updater` (`prepstick-update`). The app (`prepstick`, `crates/server`, `crates/launcher`) never links it and stays TLS-free; `cargo-deny` keeps banning TLS crates for everything except `prepstick-update` (a per-crate ban exception, checked in CI).
- It talks only to the one update host, built into the binary. It never sends anything about the user: requests are plain GETs of the paths above, with no cookies, no query strings and a generic User-Agent `PrepStickUpdate/1.0`.
- It runs only when the user starts it, and exits when the update ends.
- The bucket's access logs are off, or kept 7 days at most.

This needs a decision record that amends the "Nothing makes outbound network calls" rule in `AGENTS.md` (see D1).

## Updating safely

The stick is exFAT, which has no transactions, and people pull sticks out. The update is a journal plus renames:

1. **Check.** Read `VERSION`, `SHA256SUMS` and `models/manifest.json`. Find which components are on the stick. Hash only the files whose size or mtime differs from `SHA256SUMS` (hashing the whole 50 GB stick on USB takes too long); "Check the whole stick" is a button for a full check.
2. **Plan.** Compare with `release.json`: the files to download, the files to delete, the space needed. See "Space" below for how the space is measured and what happens when there isn't enough.
3. **Download.** Into `.update/staging/<sha256>` on the stick. HTTP range requests, so a stopped download resumes where it ended. 2 files at a time; models one at a time. Each file is hashed as it arrives.
4. **Back up user data.** Copy `data/` to `backups/pre-update-<from>-<to>/` (the `backups/` folder exists). Chats and notes are small; photos can be large (see D5).
5. **Commit.** Write `.update/journal.json` with the list of moves, then rename each staged file into place: models, library and maps first, then engines, then the launchers, then `models/manifest.json`, `SHA256SUMS` and last `VERSION`. Each step is marked done in the journal.
6. **Clean up.** Delete the files in `remove`, the staging folder and the journal.

The launcher checks for `.update/journal.json` at start. If it's there, it refuses to start the app and says "An update did not finish. Run Update Prep Stick to finish it." Running the updater again resumes from the journal: the staged files are already checked, so it only finishes the renames. Because every new file is complete and checked before the first rename, an interrupted update always moves forward; it never needs to roll back.

The app's existing first-run check (model SHA-256 against `models/manifest.json`) still runs after an update.

## Space

### What the stick holds today

Measured on the dev stick, 2026-11-15:

| Item | Size |
|---|---|
| Qwen3.5 9B + vision projector | 5.68 GB + 0.92 GB |
| Qwen3.5 4B + vision projector | 2.74 GB + 0.67 GB |
| Speech and embedding models | 0.18 GB |
| `library/index/library.sqlite` with Full Wikipedia | 22.87 GB (one file) |
| `library/index/vectors.bin` | 0.57 GB |
| Engines and launchers, one OS | about 0.05 GB |
| One map region (Buncombe County, NC) | 0.04 GB |
| `data/` | a few MB, plus photos and added documents |

A 64 GB stick formats to about 59.6 GiB. The largest single file is the library index, not a model.

### Measuring

- **Download size** and **space needed** are separate numbers, shown separately. They are worked out from `release.json` before anything is downloaded; the sizes there are the truth, and a server `Content-Length` that disagrees is an error.
- **Free space** comes from the OS for the stick's volume (`sysinfo` Disks, already a dependency: `available_space`, `total_space`, `file_system`).
- **Cluster rounding.** exFAT stores every file in whole clusters (128 KB on a 64 GB stick). Each file's size is rounded up to the cluster size from the volume; this matters for the many small engine and license files.
- **Space needed** = the new files (rounded) + `.update/` (journal, about 1 MB) + the `data/` backup + a margin of 512 MB or 1% of the stick, whichever is larger. The margin is there because a full exFAT stick is slow and fragile, and the app writes chats after the update.
- **Space freed** = the files the update replaces or removes. Freed space only counts after the new files are in place, except in "Update in steps" below.
- Free space is checked again before each file is written, because other programs can write to the stick during a long download. A write that fails with "disk full" stops the update cleanly (see "Out of space mid-update").

### The four cases

The updater works out which case applies and shows it before the user presses anything.

**1. Enough space.** Free space ≥ space needed. The normal update: download to `.update/staging/` on the stick, check, commit. The stick works at every moment until the commit, and an interrupted commit resumes.

**2. Enough only after old files are deleted.** Free space < space needed, but free space + space freed ≥ space needed. Most likely when a large file changes: a new model, or a library index refresh on a stick with Full Wikipedia (22.9 GB old + 22.9 GB new). Two ways, in this order:

- **a. Stage on this computer (recommended, shown first).** If the computer's own disk has room for the new files, download there (the OS temp folder, `prepstick-update/<version>/`), check every file, then copy to the stick one component at a time: delete the old file, copy the new one, mark it in the journal. If the stick is pulled mid-copy, the checked files are still on the computer and the next run finishes without the internet. The updater shows the computer's free space too and deletes its temp folder when done.
- **b. Update in steps.** No room on the computer either: for each component, delete the old file, download the new one straight to the stick, check, commit, then go on. The screen says plainly: "Prep Stick won't start until this update finishes, and finishing it needs the internet." The user has to tick a box to agree. The journal records each step; a pulled stick resumes from the file it was on.

**3. Not enough even after deleting old files.** Free space + space freed < space needed. The updater shows what takes room and lets the user choose:

- **Leave out an optional component.** A list with sizes: Full Wikipedia, the Large model, each map region, optional library packs. Leaving one out deletes it and frees its space; it can be added back later if room appears. Required components (core, Standard model, essentials library) can't be left out.
- **Other files on the stick.** Files Prep Stick didn't put there (anything not in `release.json`, `SHA256SUMS` or `data/`) are summed and listed by folder, largest first, with "Open the stick" so the user can move them off. The updater never deletes them.
- **Old backups.** `backups/pre-update-*` folders from earlier updates are listed with sizes and can be deleted from here (the newest is kept unless the user says otherwise).
- **Photos and added documents in `data/`** are listed with their size, but the updater never deletes them. The user moves them in Prep Stick.

The space numbers update as the user picks. **Update** stays disabled until there is room, and says how much is still missing.

**4. The release doesn't fit this stick.** The required components alone need more than the stick's total size (`stick_bytes_min` in `release.json` is larger than `total_space`). No update is offered: "This version needs a stick of at least 128 GB. Your stick keeps working as it is." The stick stays on its version. A release that drops support for a stick size is a MAJOR version.

### The `data/` backup

The backup needs space too. If it doesn't fit after the choices above, the updater offers to save the backup on this computer instead (a folder the user picks), or to skip it after a warning: "If the update fails, your chats could be lost." It never skips silently. (D5 decides whether large photos go in the backup.)

### Out of space mid-update

If a write fails with "disk full" (another program filled the stick, or the size rounding was off):

- During download: stop, keep everything already checked in staging, show the new space numbers and the choices from case 3. Pressing **Update** again continues from where it stopped.
- During commit (renames): renames don't use new space on exFAT, so this should not happen; if it does, the journal stays, the launcher refuses to start, and the updater on its next run treats it as case 2b for the remaining files.

### Filesystem check

The updater reads the stick's filesystem type. On FAT32 (someone reformatted the stick), files over 4 GiB can't be written: the 9B model (5.68 GB) and the library index. The updater says which components can't be stored, offers to leave out the optional ones, and stops if a required one is affected, with a note that the stick needs exFAT. NTFS and APFS sticks work but are reported, since other computers may not read them.

### Making updates smaller (recommended change to the library)

The one-file library index is the main space problem: any change to any pack (an essentials fix, a new FEMA guide) replaces all 22.9 GB on a stick with Full Wikipedia, and needs that much free space. Splitting it into one index file per pack (`library/index/<pack>.sqlite`, opened together with SQLite `ATTACH`) would turn an essentials refresh into a download of a few hundred MB and make case 2 rare. This is a change to `crates/library` and `tools/library-build` and needs its own decision record (D6). It should land before the first sticks ship, since changing it later is itself a 23 GB update.

## Updating the updater

A running program can't replace itself on Windows, and the stick's updater may be too old to read a newer `release.json`.

- The update launcher copies `prepstick-update` to the computer's temp folder and runs it from there (the Linux launcher already copies the app to `~/.cache/prepstick/`). It can then replace its own files on the stick like any other file.
- If `stable.json` says `min_updater` is newer than this updater, it downloads the newer updater for this OS first (listed in `release.json` as component `updater`), checks it, and hands over to it.

## Where the first updater comes from

Sticks sold before the updater exists can't run it. **The updater has to ship on the first sticks sold**, even if no update exists yet. Until then, "Update Prep Stick" says "This stick is up to date." Sticks already made without it can get it as a manual download (copy one folder onto the stick).

## Changing the model (for example Qwen3.5 to a newer one)

A new model is a MINOR release and goes through the same gates as v1:

1. Add it to `packaging/models/manifest.json` and `sources.txt` with its SHA-256 and license.
2. Run the safety eval and the retrieval benchmark; record the result in `evals/gate.json`. The release script refuses to publish a release whose model has no passing gate (as `make-stick.sh` does today).
3. Add `model_replacements` so settings follow, and put the old file in `remove`.
4. A decision record says why the model changed.

## Release pipeline

`scripts/publish-release.sh VERSION` (run by Donn on a trusted machine, not in CI):

1. Build the stick image with `make-stick.sh --require-all` (already signs and notarizes).
2. Write `release.json` from the image: walk the files, map each to its component, hash it.
3. Upload every object not already in `objects/` (skip by hash).
4. Sign `release.json` and `stable.json` with the offline key, then upload them. `stable.json` goes last, so nothing points at a release before its files exist.
5. Check: run the updater against the bucket from an old test stick, then `scripts/stick-sums.sh --check` on it.

## Hosting

Recommended: **Cloudflare R2** behind a custom domain. A full update moves 3 to 10 GB per stick; R2 doesn't charge for downloads, where S3 egress would cost about $0.09 per GB (around $0.50 per stick update for a 6 GB model). Storage of a few hundred GB costs a few dollars a month. Backblaze B2 behind Cloudflare is the fallback.

## Phases

- [ ] **U0. Decisions.** D1 to D6 answered and recorded.
- [ ] **U0b. Library index split per pack** (if D6 is yes), before the first sticks ship.
- [ ] **U1. Ship-ready base (must land before the first sticks ship).** `VERSION` on the stick, the run lock, the journal check in the launcher, the `prepstick-update` crate with the check, plan, download, commit and resume steps, the loopback UI, the three update launchers, Ed25519 verification, cargo-deny scoped exception. Space: the four cases, staging on the computer, update in steps, FAT32 check. Tests: interrupted commit at each step, bad hash, bad signature, each space case (with a small test volume: a disk image on macOS and Linux, a VHD on Windows), disk full mid-download, resume after pull.
- [ ] **U2. Release pipeline.** `publish-release.sh`, the bucket and domain, the signing keys and the key-rotation runbook.
- [ ] **U3. Update from a file.** Offline bundle format and the "Update from a file" path.
- [ ] **U4. Optional components.** Add or remove map regions and library packs from the updater.
- [ ] **Gate.** An old test stick at 1.0.0 updates to a release with a new model on Windows, macOS and Linux; pulling the stick at five random points mid-update and running the updater again ends in a working stick with its chats intact.

## Decisions for Donn

- **D1. Network exception.** Allow a separate updater binary to reach one update host, under the limits in "The network exception"? (Recommended: yes.)
- **D2. Host.** Cloudflare R2 with a custom domain? Which domain?
- **D3. Who gets updates.** Free for everyone, paid, or a subscription (still open in the v1 plan). If paid, the bucket needs a license key and the "no account, nothing about the user" promise gets harder. Recommended: free for everyone. Any time limit (such as 12 months of updates) needs a license key on the stick.
- **D4. Signing key custody.** Who holds the offline Ed25519 key and the backup key.
- **D5. Data backup size.** Back up all of `data/` before each update, or skip photos when they are large.
- **D6. Split the library index per pack.** One index file per pack so a library refresh downloads only the pack that changed (see "Making updates smaller"). Recommended: yes, before the first sticks ship.
