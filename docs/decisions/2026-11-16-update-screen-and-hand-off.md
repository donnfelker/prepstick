# The Update screen and running the hand-off at start

- Date: 2026-11-16
- Status: accepted. Supersedes the "not run yet" part of `2026-11-15-update-journal-notice-and-handoff-u1.md`.

## Decision

- **Offer at start.** After the single-instance lock is taken, when the scan offers a full file, the launcher serves the Update screen (Field Kit, `127.0.0.1`, a new random port and session token, `docs/api.md` "Update screen") with **Update** and **Not now**. Not now starts Prep Stick and the same tab goes to the app. A build without update keys shows "This Prep Stick build can't read update files." with only **Start Prep Stick**, when a newer full file is present.
- **Repair is offered once per file.** A same-version file that was applied or declined is remembered by its `body_sha256` in `<data>/update-seen.json`, so a file left in Downloads is not offered at every start. Newer files are always offered.
- **Hand-off.** Update drops the lock, runs `prepstick_update::hand_off`, and starts the new launcher with only the frozen `--apply <file> --stick-root <root>`. Two optional environment variables pass the rest: `PREPSTICK_UPDATE_URL_FILE` (the new launcher writes its screen address there and the open tab goes to it) and `PREPSTICK_UPDATE_CONFIRMED=1` (Update was pressed, so case 1 starts at once). A launcher that ignores them opens its own tab. The old launcher waits, then deletes the hand-off temp folder.
- **The new launcher** (`--apply`) takes the lock, shows the plan and its choices (case 2 tick box, case 3 lists, backup choice), applies, and then starts Prep Stick in the same process; the tab goes to the app. `--yes` applies in the terminal with no screen.
- **Journal at start.** Staging complete: finished there and the start goes on. Staging incomplete: handed to the update file named in the journal, or one found by `body_sha256` on the stick or in Downloads. Otherwise, or unreadable, U1's notice page and no start.

## Why

The old launcher must stay simple and the new one owns every rule, so the only thing they share is the frozen argument list. Passing the rest through optional environment variables keeps that contract and lets one browser tab follow the whole update.
