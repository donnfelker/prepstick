# The AppImage holds only the launcher and uses the stick's engines

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05)

## Decision

`bin/linux-x64/Prep_Stick.AppImage` (4.5 MB) contains `prepstick`, an `AppRun` that walks up from `$APPIMAGE` to the folder holding `models/manifest.json` and passes it as `--stick-root`, a desktop file, and the icon. It uses the engine folders already on the stick. It is built by `packaging/linux/make-appimage.sh` with pinned appimagetool 1.9.1 and the static type2 runtime 20251108 (needs `fusermount`, not libfuse2). `start-linux.sh` stays the main Linux path and the one README.txt tells users to run.

## Why

An AppImage cannot run from a noexec stick, so where it can run at all, the stick's own engines can run too. Bundling the engines would add about 60 MB of duplicate files. Placing it in `bin/linux-x64/` follows the plan's layout and keeps the stick root to one launcher per OS.

## Follow-up

Test a double-click on a real Ubuntu and Fedora desktop. Hosts without FUSE can run it with `--appimage-extract-and-run`.
