# Stick updates: spec and plan

Plan created: 2026-11-15. Revised 2026-11-15: update files read by the launcher replace the online updater.
Decision record: `docs/decisions/2026-11-15-offline-update-files.md`
Status: accepted design. D1 to D4 decided 2026-11-15.
Answers two Phase 0 items in `docs/plans/2026-11-05-prep-stick-v1.md`: the update delivery (this spec) and the update model (free, for now).

## Goal

A stick left in a drawer for a year, or five, can be brought to the newest release in one step, whether one release or a hundred came out in between. The user downloads an update file however they like, puts it where the launcher finds it, and starts Prep Stick. Chats, notes, settings, pins, photos and added documents are kept. A stick that is pulled out mid-update never ends up unable to start.

## Non-goals

- Prep Stick never goes online, not even to check for updates. The user fetches the file.
- No updater app, no accounts, no license keys, no telemetry. Updates are free for now (see the decision record).
- No chains of updates. Every update file is complete on its own (see "Any version to the newest").
- The update file is not a program and does nothing on its own (see "The update file").

## How the user updates

1. On any computer, go to the download page (`https://updates.prepstick.ai`, printed on the quick-start card and in `README.txt`) and download **Prep Stick update** (`PrepStick-1.7.0.prepstick-update`). It is one file.
2. Plug in the stick. Leave the file in the computer's Downloads folder, or copy it onto the stick.
3. Start Prep Stick as usual (double-click the launcher).
4. The launcher finds the file, checks it, and opens the browser on an **Update** screen: this stick's version and date, the update's version and date, what changes, the space it needs and the stick's free space. One orange button: **Update**. A secondary button: **Not now** (starts Prep Stick as it is; the file is left alone).
5. Progress shows per step. When done: "Prep Stick is up to date (1.7.0)." The update file is deleted from the stick if it was there (one left in Downloads stays; the screen says so). Prep Stick then starts.

### How the user knows an update may exist

Prep Stick is offline, so it can't know. It can tell the stick is old:

- About shows the version and build date, and the download page address. Both come from `VERSION` at the stick root: line 1 the version, line 2 the build date (`YYYY-MM-DD`, UTC), written by `make-stick.sh`.
- When the computer's clock is more than 6 months past the stick's build date, the home screen shows a quiet one-line notice: "This Prep Stick is from November 2026. Newer versions may be at updates.prepstick.ai." It can be dismissed for 6 months. Nothing is fetched.

## The update file

One file, `<name>.prepstick-update`. Unzipping, renaming or double-clicking it does nothing useful: it is encrypted, and only a launcher on a Prep Stick can open it.

### Layout

```
magic "PSUPDATE" + format version (u16)          frozen forever
header (JSON, signed, not encrypted):
  version, released, kind (full | addon), components, sizes,
  min_stick_bytes, signing key ids, recipients
signatures: Ed25519 over (header + body hash), one per signing key
recipients: the content key, wrapped once per launcher key (key id → wrapped key)
body: XChaCha20-Poly1305 encrypted chunks (1 MiB each, own nonce and tag)
      holding a tar of the release files plus release.json
```

- **Signed.** The launcher carries the Ed25519 public keys. A file whose signature doesn't verify is refused before anything is decrypted: "This file isn't a Prep Stick update, or it's damaged. Download it again."
- **Encrypted.** Each update has a random content key. That key is wrapped (encrypted) once for every launcher key in use, and each launcher carries its own launcher key. A launcher finds its key id in the recipient list and unwraps the content key. The cipher is the same XChaCha20-Poly1305 the passphrase lock uses.
- **Chunked.** 1 MiB chunks are checked one at a time, so a 5 GB file never sits in memory and a damaged chunk is found at its position.
- **The header is readable without the key** (version, sizes, components) so the launcher can show the Update screen and the space numbers before decrypting anything. It holds nothing sensitive.

### What protection this gives

- Someone who downloads the file without a stick gets nothing they can run.
- Every stick holds a launcher key. A technical owner could pull it out of the binary and decrypt update files. That's accepted (Donn, 2026-11-15): when a key leaks, new launchers get a new key (see "Keys across many versions").
- The models (Apache 2.0) and the library (public domain and Creative Commons) are free to share anyway. What the encryption guards is the packaged app.

## Any version to the newest

The main rule: **every update file brings a stick from any earlier version to its version.** Nothing has to be applied in between.

### Full files, not changes

- A **full** update file holds every file of every required component: the launchers and engines for all three OSes, the Standard model and its projector, the embedding and speech models, the essentials library, the `Read Without the App/` folder (component `fallback`, `docs/fallback-folder.md`), licenses, `README.txt`. It does not depend on what is on the stick.
- When applying, the launcher skips files whose SHA-256 already matches, so a small update writes little to the stick even though the file is large.
- Optional components ship as **add-on** files: `PrepStick-addon-large-model-1.7.0`, `PrepStick-addon-wikipedia-full-2026-12`, `PrepStick-addon-map-<region>-2026-12`. The full file lists which add-on versions it works with. After a full update, the Update screen lists the add-ons on the stick that are out of date, with their download names, and says whether the old ones keep working until replaced or must be replaced (when their format changed).

Rough sizes (Standard model and essentials only, with the index split per pack): the full file is about 4 to 6 GB. The Large model add-on is about 6.6 GB; Full Wikipedia is about 23 GB.

### The installer comes from the new file

An old launcher can't know about changes made after it was built: new file layouts, new data migrations, new space rules. So the old launcher does only the part that never changes, and hands over:

1. **Old launcher (the frozen part):** read the magic and format version, verify the signature, unwrap the content key, decrypt the body's first entry, which is the new launcher for this OS. Copy it to the computer's temp folder and run it with `--apply <file>`.
2. **New launcher (everything else):** reads `release.json`, checks space, backs up `data/`, writes the files with the journal, cleans up. It knows the newest layout because it is the newest code.

The frozen part is small (a few hundred lines) and has its own tests that must pass for every release: an update file built by today's code is opened by the launcher binary from 1.0.0, kept as a test fixture for each OS. A change to the envelope means a new format version that new launchers read alongside the old one, and update files keep using the old format until every supported launcher reads the new one.

### User data across many versions

The new app owns `data/` and migrates it on its first start, as it does today:

- SQLite: `MIGRATIONS` in `crates/server/src/db.rs` runs every step from the database's `user_version` to the newest, in order. Rule: never remove or edit a released migration; only add. Test: a fixture database from every released version is migrated to the newest in CI.
- `data/settings.json`: read with defaults for missing fields (as today). Settings that change meaning get a numbered migration like the database.
- Models: `release.json` carries `model_replacements`, a complete map from every model id ever shipped to its current replacement, so a setting from five versions ago still lands on a model that exists.
- Pins, notes and photos keep their formats, or get a migration.
- The passphrase lock: migrations of sealed fields run after unlock, so a locked stick updates its files at once and migrates its data the first time the user unlocks.

### Keys across many versions

- **Launcher keys (decryption).** Every launcher key ever shipped stays in the recipient list of new update files; one more wrapped key costs 72 bytes. So a stick from 2026 opens a 2031 update. A leaked key is not removed: whoever has it can open files either way, and removing it would strand honest old sticks. New launchers get a new key so later leaks don't widen.
- **Signing keys (trust).** Update files are signed with the current signing key and every older one that is still trusted, so an old launcher always finds a signature it can check. A signing key is dropped only if it is compromised; then old sticks need one manual step (a download that replaces the launcher by hand), which the download page explains.
- The private keys live offline with Donn (D1), never in git or CI.

### Version rules

- Newer than the stick: offered as an update.
- Same version: offered as **Repair** (rewrites any file whose hash doesn't match; fixes a damaged stick).
- Older than the stick: refused: "This stick is newer (1.7.0) than this update (1.5.0)."
- Format newer than this launcher can read: "This update needs a newer Prep Stick launcher. Download the bridge update from the download page." An escape hatch; the goal is to never need it.

## Where the launcher looks for update files

At start, before the app opens:

1. The stick's root and `updates/` folder.
2. The computer's Downloads folder, files named `*.prepstick-update` only. Read only, never moved.

It reads only the headers (a few KB) and picks the newest full file and any add-ons. With nothing found, start-up is unchanged. Reading from Downloads matters for space: the stick then only needs room for the new files, not for the update file too.

## Applying safely

exFAT has no transactions and people pull sticks out. Applying is a journal plus renames:

1. **Check.** Read `VERSION`, `SHA256SUMS` and `models/manifest.json`. Hash only files whose size or mtime differs from `SHA256SUMS`; **Repair** hashes everything.
2. **Plan.** Compare with `release.json`: the files to write, the files to delete, the space needed (see "Space").
3. **Back up `data/`** to `backups/pre-update-<from>-<to>/`.
4. **Extract** each changed file to `.update/staging/`, checking its SHA-256 as it is written.
5. **Commit.** Write `.update/journal.json`, then rename each staged file into place: models, library and maps first, then engines, then launchers, then `models/manifest.json`, `SHA256SUMS`, and last `VERSION`. Each step is marked done.
6. **Clean up.** Delete the files in `remove`, staging and the journal, and the update file if it was on the stick.

If `.update/journal.json` exists at start, the launcher does not start the app. It finishes the commit from the staged files (already checked), which needs neither the update file nor the internet. If staging was incomplete, it asks for the update file again.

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

- **Space needed** comes from the update file's header and `release.json`, never from guessing. It is the changed files (each rounded up to the volume's cluster size, 128 KB on a 64 GB exFAT stick) + the `data/` backup + `.update/` (about 1 MB) + a margin of 512 MB or 1% of the stick, whichever is larger. The margin is there because a full exFAT stick is slow and the app writes chats after the update.
- **Free space** and the filesystem type come from the OS for the stick's volume (`sysinfo` Disks, already a dependency).
- **The update file itself** counts against the stick only when it is on the stick; the screen suggests leaving it in Downloads when space is tight.
- **Space freed** is the files the update replaces or removes. It counts only after the new files are in place, except in case 2.
- Free space is checked again before each file, since other programs can write to the stick during a long update.

### The four cases

The launcher works out which applies and shows it on the Update screen before the user presses anything.

**1. Enough space.** Normal apply. The stick works at every moment until the commit, and an interrupted commit resumes.

**2. Enough only after old files are deleted.** Most likely when a large file changes (a new model; a library refresh with Full Wikipedia, 22.9 GB old plus 22.9 GB new). The launcher replaces one component at a time: delete the old file, extract the new one, check, commit. The screen says: "Prep Stick won't start until this finishes. Keep the update file until it's done." The user ticks a box to agree. If the stick is pulled, the next start resumes from the file it was on, which needs the update file (still in Downloads or on the stick).

**3. Not enough even after deleting old files.** The screen shows what takes room and lets the user choose:

- **Leave out an optional component.** A list with sizes: Full Wikipedia, the Large model, each map region. Leaving one out deletes it; its add-on can be applied later when there's room. Required components can't be left out.
- **Other files on the stick.** Files Prep Stick didn't put there (not in `release.json`, `SHA256SUMS` or `data/`) are summed and listed by folder, largest first, with **Open the stick**. Never deleted by Prep Stick.
- **The update file**, if it's on the stick: "Move it to this computer's Downloads folder to free 4.8 GB."
- **Old backups** (`backups/pre-update-*`), with sizes, can be deleted here; the newest is kept unless the user says otherwise.
- **Photos and added documents** in `data/` are listed with their size; the user removes them in Prep Stick. Never deleted by the update.

The numbers update as the user picks. **Update** stays disabled until there is room and says how much is still missing.

**4. The release doesn't fit this stick.** The required components alone need more than the stick holds (`min_stick_bytes` in the header is larger than the volume's total size). No update is offered: "This version needs a stick of at least 128 GB. Your stick keeps working as it is." Dropping a stick size is a MAJOR release.

### The `data/` backup

If the backup doesn't fit after the choices above, the launcher offers to save it on this computer (a folder the user picks), or to skip it after a warning: "If the update fails, your chats could be lost." It never skips without asking. The backup holds all of `data/`, photos and added documents included (D3).

### Out of space mid-update

If a write fails with "disk full": stop, keep what's already staged and checked, show the new numbers and the case 3 choices. **Update** continues from where it stopped. Renames don't need new space on exFAT, so a commit should never hit this; if it does, the journal stays and the next start continues as case 2.

### Filesystem check

On FAT32 (a reformatted stick), files over 4 GiB can't be written: the 9B model and the library index. The screen names the components that can't be stored, offers to leave out the optional ones, and stops if a required one is affected, with a note that the stick needs exFAT. NTFS and APFS work but are noted, since other computers may not read them.

### Making updates smaller (recommended library change)

With one index file, any change to any pack replaces all 22.9 GB on a stick with Full Wikipedia. One index per pack (`library/index/<pack>.sqlite`, opened together with SQLite `ATTACH`) makes Full Wikipedia its own add-on and keeps the full update file small. This changes `crates/library` and `tools/library-build`, and lands before the first sticks ship, since changing it later is itself a 23 GB update. Decided (D2): `docs/decisions/2026-11-15-library-index-per-pack.md`.

## Changing the model

A new model is a MINOR release and goes through the same gates as v1 (`docs/decisions/2026-11-15-stay-on-qwen35.md`):

1. Add it to `packaging/models/manifest.json` and `sources.txt` with its SHA-256 and license.
2. Pass the safety eval, the retrieval benchmark and `evals/gate.json`. The build refuses an update file whose model has no passing gate.
3. Add it to `model_replacements` and put the old file in `remove`.
4. A decision record says why.

## Building and publishing

`scripts/make-update.sh VERSION` (Donn, on a trusted machine; never in CI, which has no keys):

1. Build the stick image with `make-stick.sh --require-all` (signs and notarizes the binaries, as today).
2. Write `release.json` from the image: each file, its component, SHA-256 and size; `remove`; `model_replacements`; compatible add-on versions.
3. Pack the full file and each add-on that changed: tar, encrypt in chunks with a new content key, wrap it for every launcher key, sign the header with every trusted signing key.
4. Test before publishing: apply the new file to a fixture stick of every released version (1.0.0 onward) on each OS, then `scripts/stick-sums.sh --check` and start the app.
5. Upload to the download page.

## Hosting

Files and the download page live at `updates.prepstick.ai` (D4). Any static file host works, since nothing on the page is secret. Cloudflare R2 behind that domain is the pick: no download fees on 5 to 23 GB files, where S3 charges about $0.09 per GB. Keep the last few versions available for repair.

## Phases

- [x] **U0. Decisions.** D1 to D4 recorded 2026-11-15.
- [x] **U0b. Library index split per pack** (D2), before the first sticks ship. _One `<pack>.sqlite` and `<pack>.vectors.bin` per pack, each on its own connection (`docs/decisions/2026-11-15-library-index-connections.md`); Essentials-only ranking unchanged. Commits ef2897b to 19f9396, merged in 4787f69._
- [ ] **U1. Before the first sticks ship.** The launcher keys and signing keys made; the frozen envelope reader in the launcher; `VERSION` on the stick; the journal check at start; the stale-stick notice; the 1.0.0 launcher saved as a test fixture. A stick that ships without the envelope reader can never read an update file. Reader, VERSION, journal check and notice: commits b1c3dc3 to 9ad42ce.
  - [x] Frozen envelope reader: `crates/update` (`prepstick-update`), format 1 in `docs/update-file-format.md` (`docs/decisions/2026-11-15-update-envelope-v1.md`). Signature check, content key unwrap, streaming chunk reader with the signed body hash, version rules, the scan of the stick root, `updates/` and Downloads, and `hand_off` (decrypts the new launcher for this OS and CPU to the temp folder and returns `--apply <file> --stick-root <root>`). Tests: round trip, tampered header, signature and chunk, reordered chunks, truncated file, wrong body hash, unknown signing key, no recipient, old and new keys together, a 5 MiB body in 4 KiB and 1 MiB chunks, newer format, the scan.
  - [x] Key slots: release builds embed keys from `PREPSTICK_SIGNING_PUBKEYS` and `PREPSTICK_LAUNCHER_KEYS`; `build.rs` refuses `test-` ids; `PREPSTICK_REQUIRE_UPDATE_KEYS=1` makes missing keys fail the build (`docs/decisions/2026-11-15-update-keys-at-build-time.md`). Test keys only in `crates/update/src/test_keys.rs`.
  - [ ] The production launcher keys and signing keys made (Donn, D1), and given to the release build.
  - [x] `VERSION` on the stick: two lines, version then build date (`docs/decisions/2026-11-15-stick-version-file.md`); the launcher reads it, falls back to its own version and build date, and reports `stick` and `updates_found` in `/api/status`.
  - [x] Journal check at start: with `.update/journal.json` present the launcher does not start; it opens a Field Kit notice page, "An update did not finish. Run it again to finish it.", and exits (`docs/decisions/2026-11-15-update-journal-notice-and-handoff-u1.md`).
  - [x] Stale-stick notice on the chat home screen, and the version, build date and download page on About.
  - [ ] The 1.0.0 launcher saved as a test fixture for each OS, with a test that it opens an update file built by today's code. This can only be done once 1.0.0 is built; the fixture and its test land then.
  - Not run yet, by choice: the launcher finds, checks and lists update files, and logs the one it would offer, but does not run the hand-off. `--apply` does not exist until U2, and `prepstick --apply <file>` prints "Applying updates is not built yet (U2)." and exits with code 2. Running the hand-off at start (behind the Update screen) lands with U2 and must ship on the first sticks: a launcher that only lists files can never update itself. Done in U2 (1dff26e): the hand-off runs behind the Update screen and `--apply` applies the file.
- [x] **U2. Applying.** `--apply`: check, plan, backup, extract, commit, resume, the four space cases, FAT32 check, Repair, version rules, the Update screen (Field Kit). Tests: interrupt at every step, bad signature, unknown key, damaged chunk, each space case on a small test volume (a disk image on macOS and Linux, a VHD on Windows), disk full mid-extract, migration from every fixture database. _Engine in `crates/apply`, `--apply` and the Update screen in the launcher, fixture databases in `fixtures/databases/`. Commits a10781c to 412b937, 0b8bcae, efadff9, a6e7c85 and 61b7ff0 on `build/u2-apply`. Disk images behind `#[ignore]`: hdiutil on macOS (run here, with a real disk full), loop devices on Linux (sudo) and diskpart VHDs on Windows (administrator), written but not run here. Add-on files are offered at start and applied by the running launcher (`docs/decisions/2026-11-16-add-ons-at-start.md`) Merged into `build/v1-foundation` in 9e8f372._
- [x] **U3. Building.** `make-update.sh`, add-on files, the key-rotation runbook, the download page. _`tools/make-update` and `scripts/make-update.sh` (components and add-on names: `docs/decisions/2026-11-16-update-file-components.md`; keys: `docs/decisions/2026-11-16-make-update-keys.md`, `docs/update-keys-runbook.md`), `docs/download-page.md`. End-to-end tests build files with the test keys and apply them with `crates/apply`. Commits 8668f03, c0bb541, 3992ba4, dd465b9 and 7bdb829 on `build/u3-make-update`; review fixes cfe31ec to 01b54a1 (published add-ons are listed, not built again: `docs/decisions/2026-11-16-addon-files-built-once.md`). Not run yet: a build from a real `--require-all` image with production keys (they don't exist yet), and the per-OS fixture sticks (Gate). Merged in 24c6979; the book pack and region add-ons are packed since 94fbc6c._
  - [x] Full files carry `Read Without the App/` as the required component `fallback` (`docs/fallback-folder.md`). _c0bb541 (`tools/make-update/src/image.rs`, `FALLBACK_DIR`)._
- [ ] **Gate.** A 1.0.0 stick, and a stick from each later release, update straight to the newest on Windows, macOS and Linux with chats intact; pulling the stick at five random points and starting again ends in a working stick.

## Decisions for Donn

- **D1. Key custody.** Decided: Donn holds the private signing keys and launcher keys in his password manager, with a second copy offline (an encrypted USB drive or paper, stored away from the computer). Update files are built and signed on Donn's own computer only.
- **D2. Split the library index per pack.** Decided: yes, before the first sticks ship.
- **D3. Data backup size.** Decided: back up all of `data/`, photos included.
- **D4. Download page domain.** Decided: `updates.prepstick.ai`, files on Cloudflare R2 behind it.
