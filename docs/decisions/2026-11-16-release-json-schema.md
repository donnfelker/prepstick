# release.json schema 1

- Date: 2026-11-16
- Status: accepted

## Decision

`release.json` (types in `crates/common/src/release.rs`) travels in the update body right after the launchers. Schema 1 fields: `schema`, `kind` (`full` or `addon`), `version`, `built` (`YYYY-MM-DD`), `min_stick_bytes`, `components` (each: `id`, `required`, optional `title` and `version`, `files` with `path`, `sha256`, `bytes`), `remove`, `model_replacements`, `addons` (component, compatible versions, download name, `must_replace`) and `filesystem_features` (`large_files` when a file is over 4 GiB). Unknown fields are kept. A higher `schema` gets the bridge message.

- Paths are relative, `/` separated, with no `..`, drive letters or backslashes, unique when compared without case (exFAT and NTFS fold case), and never under `data/`, `backups/` or `.update/`.
- A release never lists `VERSION`, `SHA256SUMS` or `release.json`. The launcher writes those itself after an update: `VERSION` from `version` and `built`, `release.json` as the release it applied plus the optional add-on components already on the stick, and `SHA256SUMS` as the old lines with the new release files, removed files dropped, in `scripts/stick-sums.sh` format.
- The stick keeps its `release.json` at the root, so the next update knows which optional components (Full Wikipedia, the Large model, map regions) it holds and can offer to leave them out.

## Why

The new launcher needs per-file hashes and sizes to skip files that already match, plan the space, and check each staged file. Generating the three bookkeeping files on the stick keeps them right when add-ons are on it, which a file packed at build time could not know. Keeping the applied release on the stick avoids guessing components from folder names.

## Follow-up

W2 (`make-update`) writes `release.json` from a stick image under these rules.
