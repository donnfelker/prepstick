# Add-on files are built once; `make-update addon` takes maps and packs only

- Date: 2026-11-16
- Status: accepted; the reason in its first bullet (a missing pack would lose its credits in `LICENSES.md`) is superseded by `2026-11-16-addon-pack-credits-in-own-file.md`. Adds to `2026-11-16-update-file-components.md`.

## Decision

- **Built once, listed again.** Each build seals a file with a new random content key and nonce prefix, so the same add-on built twice has other bytes and another SHA-256 under the same name. `make-update build --published DIR` reads an earlier release's `downloads.json`. An add-on whose file name is listed there is not built again: the published file in `DIR` must have its listed SHA-256, the same component, version and content size, and be verified by every current signing key and opened by every current launcher key. Its entry is copied into the new `downloads.json` and `SHA256SUMS`. `scripts/make-update.sh` passes every earlier `~/prepstick-updates/<version>/files` folder.
- **Rebuilt only after a key rotation.** A published add-on that fails the key check stops the build; `--rebuild-addon <id>` builds it again. R2 holds add-ons at `addons/<id>/<version built in>/<file>`, so a rebuilt file never replaces a published object (`docs/download-page.md`).
- **The image holds every add-on owners may have.** `make-update build` stops when an add-on that a `--previous` release lists in `addons`, or that `history.json` names, is not in the image, unless `--allow-missing-addon <id>`. A full update writes `library/LICENSES.md` for the image's packs, so a missing pack would lose its credits on sticks that hold it. `make-update.sh` builds its image with `--include-pack wikipedia-full`; other add-on packs (self-reliance, once W8 lands) are added after `--`.
- **`make-update addon` builds map regions and library packs only.** Its `--id` must be `map-<region>` (every file `maps/<name>-<region>.<ext>`) or `pack-<id>` or `wikipedia-full` (files under `library/packs/`, `library/index/<pack>.sqlite` or `.vectors.bin`, `library/LICENSES-<pack>.md`). Model files (`models/`, `*.gguf`), required component ids and every other path are refused: models and the stick's own parts come only from `make-update build`, which runs the safety gate. Paths compare case-insensitively.
- **An add-on's smallest stick** from `make-update addon` is the full release's `min_stick_bytes` plus its own files, read from `--full-release <release.json>` (the file `make-update build` writes). Without it, `--min-stick-bytes` is required.

## Why

- Building every add-on again each release gave the download page a SHA-256 that did not match the file already on R2, and replacing the file would offer it again to owners who applied it (they are remembered by body hash). Keeping each release's output folder costs disk space on Donn's computer only.
- A versioned folder per add-on build is the simplest way to keep "never replace a published file" true across key rotations. The alternative, giving new launchers every old launcher key, changes the key plan (D1) and was left out.
- Limiting `addon` to the two cases it exists for (regions from `tools/map-build`, packs from `tools/library-build`) is simpler than running the gate and a required-path list inside it, and keeps one path for models.
- Release.json's own check (crates/common) now also refuses `Data/`, `Backups/` and generated paths in any case, since exFAT and NTFS fold case.
