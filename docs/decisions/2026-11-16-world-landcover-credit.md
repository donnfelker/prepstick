# Credit ESA WorldCover for the world land cover

- Date: 2026-11-16
- Status: accepted

## Decision

The world overview credits ESA WorldCover 2020 (CC BY 4.0, contains modified Copernicus Sentinel data) for the land cover it draws at zoom 0 to 7. The credit is in `ATTRIBUTION.md`, the `region-world.json` attribution list (shown in the map corner), and the credits in `docs/maps.md`. This corrects the licensing line in `2026-11-16-protomaps-world-source.md`, which said the tiles were only OpenStreetMap data plus Natural Earth; the rest of that record stands.

## Why

The Protomaps basemap's `landcover` layer at low zoom comes from the Daylight landcover theme, which is vectorized from ESA WorldCover. The UI draws that layer, so its CC BY 4.0 license needs a credit. Dropping the layer would have avoided the credit but leaves the world map plain green and grey at the zooms where it is seen most.

## Follow-up

The pinned extract hash is now checked in code (`PROTOMAPS_EXTRACT_SHA256` in `tools/map-build/src/world.rs`): `map-build world` refuses to install an extract of build `20261115` at zoom 8 whose SHA-256 differs from the one in the Protomaps record.
