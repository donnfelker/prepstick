# The merged launch work in update files: book pack, region add-ons, fallback, .fseventsd

- Date: 2026-11-16
- Status: accepted; its first bullet (the book pack in every release image) is superseded by `2026-11-16-addon-pack-credits-in-own-file.md`, and its opt-in rule for region add-ons by `2026-11-17-every-release-ships-all-maps.md`. Adds to `2026-11-16-addon-files-built-once.md` (its line on add-on packs after `--`) and `2026-11-16-update-file-components.md`.

## Decision

- **The book pack is in every release image.** `scripts/make-update.sh` builds its image with `--include-pack wikipedia-full --include-pack self-reliance`, so the self-reliance pack (W8) is the add-on `pack-self-reliance` and its credits stay in `library/LICENSES.md` on every update, like Full Wikipedia. The add-on file is built but not uploaded until Donn's three calls on the pack are made (`docs/plans/2026-11-16-launch-and-solomon-ideas.md`, "For Donn").
- **Region add-ons go into the image with `make-stick.sh --region-addons DIR`.** DIR is `map-build extract-region` output (W4). Each `region-<id>.json` in it brings that region's own files (`basemap-`, `hillshade-`, `contours-`, `overlays-`, `gazetteer-`, `roads-` and `region-<id>.*`) into `maps/`. DIR's `ATTRIBUTION.md` and `README.txt` are not copied: the app adds each add-on's `credits_md` to the credits it serves. The flag is repeatable; a region already in `maps/` or one named `world` stops the build. `make-update.sh --region-addons DIR` passes it on. `make-update build` then makes each region the add-on `map-<id>`, as it already did for any non-overview region in `maps/`.
- **The fallback folder needs nothing new.** `make-update` already puts `Read Without the App/` in the full file as the required component `fallback` (W6); the merged test checks it lands on an installed drive.
- **`.fseventsd` is the OS's folder on every stick.** `make-stick.sh` still writes the empty `.fseventsd/no_log`, and an install from a full update file (W5) now writes it too, so a Maker-installed drive matches a `make-stick.sh` image. Neither `scripts/stick-sums.sh` nor the launcher lists `.fseventsd/` in `SHA256SUMS`, as no `release.json` lists it.

## Why

- The add-on packing in `make-update` (W2) was written before the book pack, the region add-ons and the fallback folder landed. Each fit its existing rules; only the inputs (which packs and regions reach the image) needed wiring.
- Copying a whole `map-build` output folder with `--maps` would replace the stick's `ATTRIBUTION.md` with the add-on folder's, and matching files by `*-<id>.*` would let region `nc` take `basemap-us-nc.pmtiles`. Matching by kind avoids both.
- Listing `.fseventsd/no_log` in `SHA256SUMS` broke the install match: `make-update` leaves the OS folder out of releases, so an installed drive had neither the marker nor its line. Writing the marker without listing it keeps the folder out of every list, as the apply engine already treats it.
