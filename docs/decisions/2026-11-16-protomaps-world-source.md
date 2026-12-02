# Protomaps daily build as the world map source

- Date: 2026-11-16
- Status: accepted

## Decision

The world overview tiles come from a Protomaps daily planet build (`https://build.protomaps.com/<YYYYMMDD>.pmtiles`), cut with `pmtiles extract --maxzoom=8` (range requests; nothing else of the 139.5 GB file is downloaded).

- Pinned build: `20261115` (`PROTOMAPS_BUILD` in `tools/map-build/src/world.rs`). From `builds.json`: 139,532,869,447 bytes, schema version 4.15.2, BLAKE3 `77a87421aba19e2a6d71201939683fea0fabdea403ce2a2417d795945a0a6fe9`, uploaded 2026-11-15T09:09:48Z, OSM data to 2026-11-15T04:00Z.
- Our extract: 561,362,308 bytes, SHA-256 `2f60bdc9f2c5bb03437b2cbabbf833df07ddf9c359a10a6f79a454207a10cf94`.
- `region-world.json` keeps these under `sources.protomaps`. The tiles use the Protomaps basemap schema, so the UI has a second style for it (`schema: "protomaps"`); the regional packs keep our own schema.
- Licensing: the tiles are OSM data (ODbL 1.0) plus Natural Earth (public domain). `ATTRIBUTION.md` credits OpenStreetMap contributors, Protomaps, and Natural Earth; the map corner shows "© OpenStreetMap contributors" and "Protomaps basemap, build 20261115".
- A new pin needs a new decision record. Protomaps deletes daily builds after a few weeks, so the extract is cached in `tools/map-build/out/world/` and the hashes above identify it.

## Why

One command gives a ready, well-tested basemap of the whole world, already cut into PMTiles, and the same build can supply region add-ons at higher zoom (I5). Building the planet ourselves with Planetiler needs an 80+ GB planet download and hours of compute for the same result at z0 to z8.

The build tool shells out to `pmtiles` (a separate Go program) for the download, as it already does for `osmium`, `ogr2ogr` and `curl`; no TLS crate enters the Rust dependency tree, and the app downloads nothing.

Alternatives that lost: OpenMapTiles (planet tiles are not free to redistribute), our own Planetiler run, Natural Earth only (no roads or towns past a coarse level).
