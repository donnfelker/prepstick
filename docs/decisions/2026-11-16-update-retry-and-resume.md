# Retrying a stopped update, and finishing one at start

- Date: 2026-11-16
- Status: accepted

## Decision

- **Update again finishes a stopped commit.** When a commit stops on the Update screen (an I/O error such as a Windows sharing violation, or a full disk), the journal has every file staged. Pressing Update again finishes that commit (`Prepared::run` calls the same commit as `resume`) instead of calling the file damaged. A journal left by a different update file is still refused: that file finishes it.
- **The screen prepares again after every stopped run.** The plan is worked out from the stick and journal as they are now (case 2 deletes old files before it stops), and the screen never starts a run on its own after one has stopped.
- **One backup per update file.** As soon as the `data/` backup is complete, `.update/backup.json` records it with the file's `body_sha256`. A later run for the same file reuses it and the plan counts no room for it. The record is deleted with `.update/` at the end of the update, and when Prep Stick starts, since `data/` may change after that; the backup folder itself stays.
- **Finished at start.** When a launcher finishes a left journal at start, it marks the file as seen, reads the stick's version again and scans again. If the commit replaced a launcher, the running process is the old one: it shows "The update that did not finish is done now. Start Prep Stick again to use it." and stops, so the new launcher starts the app and runs its migrations.
- **Kept add-ons and `remove`.** A full update keeps the add-ons it does not carry, minus any file its `remove` list deletes. An add-on left with no files is dropped from `release.json`, so `release.json` and `SHA256SUMS` name only files that stay.
- **`remove` limits.** `release.json` `remove` may not name `VERSION`, `SHA256SUMS`, `release.json` or anything under `.update/` (compared without case), as well as `data/` and `backups/`.
- **Old staged files.** Files in `.update/staging/` that this plan does not write (from an attempt with another file) count as free room, since the run deletes them before it writes.

## Why

Each of these was a way for a stick to be left unable to finish, or for the plan to name the wrong space case. The alternatives were heavier: re-executing the new launcher after a resume at start differs by OS (AppImage, `.app` bundles, Windows moving the running file aside), so a page that asks for one more double-click is the simpler safe choice. It happens only when a stick was pulled mid-commit.
