# Every release ships all map region add-ons

- Date: 2026-11-17
- Status: accepted

## Decision

`scripts/make-update.sh` packs the map region add-ons by default. Without `--region-addons`, it reads `tools/map-build/out/addons/maps`. Every region in `tools/map-build/regions.json` (15 world regions and 50 US states) must be in those folders, or in the image's `maps/` with `--image`, or the build stops and lists the missing ids. `--no-region-addons` builds without them, for pilot files only. This changes the opt-in rule in `2026-11-16-merged-launch-addons-in-update-files.md`, where regions went in only when `--region-addons` was passed.

## Why

Donn wants every map in each release. A default that stops on a missing region keeps a release from going out with a few maps when the folder was half built. Opt-in let a release ship with no region add-ons with no warning.

## Follow-up

- Build all 65 regions with `map-build extract-region <id>` before the first release (two are built: `new-zealand`, `us-nc`).
