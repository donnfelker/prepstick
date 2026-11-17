# U1: journal check opens a notice page; the hand-off is built but not run

- Date: 2026-11-15
- Status: superseded by 2026-11-16-update-screen-and-hand-off.md (hand-off runs at start; a left journal is resumed, and the notice page is kept only when it cannot be)

## Decision

- **Journal check.** When `<stick>/.update/journal.json` exists at start, the launcher does not take the single-instance lock or start the app server. It logs "An update did not finish. Run it again to finish it.", writes a self-contained Field Kit page (`prepstick-update-not-finished-<random>.html`) to the computer's temp folder, opens it in the browser, and exits with an error. With `--no-browser` it only logs and prints the sentence.
- **Hand-off.** `prepstick_update::hand_off` is built and tested, and the start-up scan finds and checks update files and lists them in `/api/status` (`updates_found`). The launcher does not run the hand-off yet, because the new launcher's `--apply` does not exist. `prepstick --apply <file>` prints "Applying updates is not built yet (U2)." and exits with code 2.

## Why

- A static page needs no server, token or port, so nothing else has to start on a half-updated stick. It carries its own styles and loads nothing (its CSP is `default-src 'none'`).
- Running a hand-off into a launcher that can only print "not built" would block every start that finds an update file.

## Follow-up

- Before the first sticks ship, U2 must land and the launcher must run the hand-off at start (Update screen, **Update** / **Not now**). A 1.0.0 launcher that only lists update files can never update itself. When U2 lands, the journal case also hands off to the update file when one is found.
