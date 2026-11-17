# Add-on files and out-of-date add-ons at start

- Date: 2026-11-16
- Status: accepted. Adds to `2026-11-16-update-screen-and-hand-off.md`.

## Decision

- **What the Update screen offers at start, in order:** a full file (Update, or Repair once per file); a newer full file this build has no keys for; an add-on file not applied yet; then, with no file to offer, the add-ons on the stick that are out of date.
- **An add-on file is applied by the running launcher, in its own process.** Update switches the same screen to the apply view (plan, space case, progress) and runs `prepstick-apply` on the file; then Prep Stick starts and the tab goes to the app. No hand-off: an add-on is built for the release on the stick, so this launcher already knows its rules. Not now starts Prep Stick and the file is offered again at the next start, as a newer full file is. An applied add-on is remembered by its `body_sha256` in `<data>/update-seen.json` and not offered again.
- **Out-of-date add-ons** come from `<stick>/release.json`: an optional component the release's `addons` list names, at a version it does not list (`prepstick_apply::stick_addons_out_of_date`, the same rule as the done page). They are listed on every Update screen at start. With no file to offer, the screen shows them alone with **Start Prep Stick**, once per stick version: Not now, or the done page of the update that made them out of date, records `addons-out-of-date:<version>` in `update-seen.json`.

## Why

Add-on files from the download page must be usable without the command line, and they carry no launcher worth handing off to. Showing out-of-date add-ons once per version tells the user without stopping every start; the offer screen keeps listing them while there is a file to apply.
