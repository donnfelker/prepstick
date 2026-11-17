# Applying update files (U2)

- Date: 2026-11-16
- Status: accepted

## Decision

The apply engine is its own crate, `crates/apply` (`prepstick-apply`), so the launcher's `--apply`, W2's end-to-end test and W5's `--install` share it. Choices the updater plan left open:

- **Verify first.** Prepare reads the whole body once, checking the signed `body_sha256` and reading `release.json`, before anything on the stick changes. A damaged chunk or a forged `release.json` from a leaked launcher key is caught before the backup. Extraction then reads the body again and checks every file's SHA-256 against the verified `release.json`. The cost is one extra read of the file.
- **What counts as unchanged.** A file whose size matches and whose `SHA256SUMS` line equals the release hash is not hashed on an Update (`SHA256SUMS` has no mtimes). Repair hashes every file.
- **Commit order.** Data files, then any path with an `engine-*` part (and other `bin/` files), then launchers (root `.exe` and `.sh`, `*.app/`, `bin/*/prepstick*`, `Prep_Stick.AppImage`, `bin/*/VERSION`), then `models/manifest.json`, `release.json`, `SHA256SUMS`, and `VERSION` last.
- **Journal format 1.** `.update/journal.json` is a self-contained list of renames from `.update/staging/`, the done count, and the cleanup list. Any launcher that reads format 1 can finish it, so a stick pulled mid-commit is finished at the next start from the staged files, by whichever launcher is on it. A rename that would fail on a running program (Windows) moves the old file into `.update/old/` first; that folder is deleted at cleanup or at the next start.
- **Case 2.** The largest old files are chosen to be replaced in place, one at a time, until the conservative count fits. The journal is written before the first delete, with staging incomplete, so a pulled stick asks for the update file. Files of `remove` are deleted at the start in case 2, at cleanup otherwise.
- **Left-out components** are deleted before extraction (the user chose to free that room) and dropped from the stick's `release.json` and `SHA256SUMS`.
- **Out of space mid-update.** Free space is checked before each file (its size in clusters plus 1 MiB). A full disk stops with what is staged kept; the next plan counts staged files as done.
- **FAT32.** Any file over 4 GiB in a required component stops the update with the reformat note; an optional one must be left out. NTFS, APFS and Mac OS Extended get a note.
- **Data.** All of `data/` (D3) is copied to `backups/pre-update-<from>-<to>/` through a `.partial` folder, or to a folder on the computer, or skipped after the warning. After the commit, a saved `model_id` follows `model_replacements`.
- **Empty volume.** No `VERSION` means Install: nothing to check or back up, every file written, an empty `data/` made.
- **Add-ons.** An add-on file applies only its components and does not touch `VERSION`.

## Why

Each choice keeps the stick startable at every moment the plan promises, without the engine knowing more than the release tells it.

## Follow-up

A fixture stick of every released version is updated in CI once 1.0.0 exists (plan, "Gate").
