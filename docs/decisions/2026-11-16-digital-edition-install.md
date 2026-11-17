# Digital edition: install from a full update file (I6, W5)

- Date: 2026-11-16
- Status: accepted

## Decision

The digital edition ("Prep Stick Maker") is the normal launcher plus a full update file. Nothing else ships.

- **Two ways in.** `prepstick --install --stick-root <drive> <update file>` installs in the terminal and exits. Started with no flags, outside a stick (no `models/manifest.json` in its folder or the four above), with a full `*.prepstick-update` beside it, the launcher shows the Install screen instead of failing to find a stick. "Beside" is the launcher's own folder and, for a macOS app bundle, the folder holding the bundle. With several full files there, the newest version wins.
- **Through the apply engine.** `prepstick_apply::install` checks the drive, then runs prepare, plan and run. An empty drive has no `VERSION`, so the engine's Install mode writes every file of the release and makes an empty `data/`. The launchers and `README.txt` are files of the release at their stick paths (`Start Prep Stick.exe`, `Prep Stick.app/`, `start-linux.sh`, `bin/...`), so the engine copies them to the root like any other file; a release without `README.txt` or any root launcher is refused before anything is written. The engine writes `VERSION`, `SHA256SUMS` and `release.json` last, as for an update. An install that stops (the drive pulled) is finished by running the install again with the same file.
- **The drive.** exFAT works with no note. NTFS and APFS work with the engine's note (other computers may not write or read it). FAT32 is refused with plain steps to reformat as exFAT for the computer's OS, since the larger files are over 4 GiB. Any other filesystem (ext4, Mac OS Extended, unknown) is refused with the same steps: the stick must start on all three OSes. The drive's total size must be at least the header's `min_stick_bytes`, checked from the header alone so the drive list needs no key. The drive must be empty apart from files the OS makes (`.fseventsd`, `.Spotlight-V100`, `.Trashes`, `System Volume Information`, `$RECYCLE.BIN`, `lost+found`, `._*`, `.DS_Store` and similar); Prep Stick never writes next to the buyer's own files. A drive with `VERSION` (or a `models/manifest.json` and no `.update/`) already holds Prep Stick and is refused: the launcher on it updates it.
- **The drive list.** The Install screen lists removable, writable drives from `sysinfo` (in a blocking task with a 5 second limit, since a stale network share can stall a listing), and checks each one with the same rule. Only a listed drive can be picked. The screen does not reformat drives: erasing a drive is left to the OS tools the steps name.
- **Executable bits.** Update files carry no file modes (tar entries are 0644) and exFAT has none, but APFS, NTFS under Linux and ext4 need them. After every commit (install, update, repair, resume) the engine sets the executable bit on the release's programs: `*.sh`, `*.AppImage`, `*.command`, files named `prepstick`, `llama-server`, `llama-bench`, `whisper-server`, and everything in a `.app` bundle's `Contents/MacOS/`. This matches what `scripts/make-stick.sh` marks. Errors are logged and ignored.
- **Same as a made stick.** A test runs the real `scripts/make-stick.sh` on stand-in inputs (Linux and Windows launchers and engines, one model), packs the image into a full update file with the test keys, installs it onto an empty folder, and checks every file, its contents and its executable bit match the image, and that `SHA256SUMS` matches line for line plus the `release.json` line. An installed stick also holds `release.json`, as every updated stick does. The volume label is whatever the buyer's drive has; nothing reads it.
- **Copy policy.** Buyers can share the files (research option a). The launcher and the update file work for anyone who has them, the app never checks a license, never asks for a key, and never goes online. Gating is only on the website: the download links are expiring signed links sent after purchase. The update file stays encrypted to launcher keys, which guards the packaged app from casual unpacking, not from sharing.

## Why

U2's engine already handles an empty volume, so the digital edition adds checks, a screen and no second install path. Refusing non-empty drives costs a buyer an erase, and avoids overwriting their files. A license check in an offline app would be removed by anyone who wanted to, and would break sticks for honest buyers years later when the check's server is gone.

Alternatives that lost: a separate installer program (a second binary to sign and keep in step); formatting the drive from the launcher (needs admin rights on every OS and risks erasing the wrong disk); allowing FAT32 when no file is over 4 GiB (a later release with a larger file could no longer update the stick).

## Follow-up

- `docs/download-page.md` (W2) describes the signed links for the digital edition.
- A release build with production keys is needed before a buyer can read a real file; dev builds show "This Prep Stick build can't read update files."
