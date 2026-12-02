# Map region add-ons: Protomaps tiles to z15, GeoNames places, state road graphs

- Date: 2026-11-16
- Status: accepted

## Decision

A map region add-on (I5) is a detailed region cut from the same pinned Protomaps build as the world overview (`20261115`, `docs/decisions/2026-11-16-protomaps-world-source.md`), built with `map-build extract-region <id>`:

- `basemap-<id>.pmtiles`: `pmtiles extract` of the region's boxes to z15 (street level with buildings), Protomaps basemap schema. One box uses `--bbox`; several use `--region` with a GeoJSON MultiPolygon of the boxes. The extract's SHA-256 is recorded in `region-<id>.json`, not pinned: only the world overview's extract has a pinned hash.
- `gazetteer-<id>.sqlite`: GeoNames `allCountries.zip` (CC BY 4.0), streamed through `unzip -p`, cut to the boxes. Kept: populated places (as in the world list, plus `hamlet` for places with no population figure), hospitals and medical centers (`HSP`, `HSPD`, `CTRM`), clinics, fire stations, police posts, schools and colleges, airports and airfields, huts, camps, lakes, reservoirs, ponds and bays (`water`), springs, wells and waterholes (`water_source`, which the UI says may not be drinkable), streams, waterfalls, glaciers, mountains, peaks and hills (`peak`), passes, islands, beaches, parks and reserves. Left out: historical and abandoned features (codes ending in `Q`, `PPLH`, `PPLW`, and GNIS names holding "(historical)"), churches and other buildings, and administrative areas. Names follow the world rule: the GeoNames name when it is in Latin script, else the ASCII name. Every place carries `area` (region and country). When the run has an OSM extract, hospitals, clinics, pharmacies, fuel, police and fire stations, shelters, and drinking water come from OSM instead (`docs/decisions/2026-11-16-addon-safety-places-from-osm.md`).
- `roads-<id>.bin` (US states and New Zealand, with `--roads`): the road graph from the Geofabrik extract named in the catalog, clipped to the boxes, through the same `osmium` and contraction hierarchy step as the topo regions (`tools/map-build/src/roads.rs`, `build_file`). Other world regions have no Geofabrik entry and no road graph; `--pbf` accepts any extract.
- `region-<id>.json`: `"schema": "protomaps"`, `"overview": false`, `"component": "map-<id>"`, `bbox` (the union), `boxes`, `max_zoom`, `attribution`, `credits_md` (the add-on's section of `ATTRIBUTION.md`), sizes, and `sources` (Protomaps build and extract hash, GeoNames file and hash, Geofabrik URL and date). Each step writes it (through a `.part` file and a rename) before it installs its own file, so the tiles are never in a folder without the file that marks their schema.
- Ids: world regions by name (`new-zealand`, `uk-ireland`), US states as `us-<postal code>` (`us-nc`). The update component is `map-<id>`; its files are those four in `maps/`. Packing is W2's generic add-on (`PrepStick-addon-map-<id>-<version>.prepstick-update`).

How the app treats an add-on (`crates/maps`, `ui/src/lib/mapstyle.ts`):

- It is a detailed region. "Detailed" checks (spot facts, directions, `find_place` from a point) use its `boxes`, so the sea between Norway and Iceland is not counted as detailed. Its places are regional matches, listed before world ones.
- Spot `nearby` and `nearest` come only from the detailed regions within 0.1 degrees of the point (`SPOT_OUTSIDE_MARGIN_DEG`), so add-ons on another continent are not searched. Before, `nearest` searched every region. This applies to topo packs too: a hospital just across a region's edge in a neighboring region more than 0.1 degrees away is not listed. The reason: with add-ons on two continents, the "nearest pharmacy" for a spot in Iceland came from North Carolina. The alternative that lost was searching every region and capping by distance: any cap is either too short for rural areas or long enough to reach the next region anyway.
- `Maps::attribution_md` adds each region's `credits_md` that `ATTRIBUTION.md` does not contain yet, so an add-on installed by an update file is credited without rewriting the shared file. `map-build` also writes the sections into `ATTRIBUTION.md` of the folder it builds.
- The UI draws the world overview first, then the add-ons (Protomaps style with every road, paths, rail, buildings from z13, land use, street and water names, the hospital, shelter, water, and other-place toggles, peaks, neighborhoods), then the topo regions, so the most detailed map is on top where they overlap. Labels keep the Latin-only rule.
- The map opens on the topo regions; with none, on the add-ons, or on the first add-on when their union is wider than 120 degrees of longitude (add-ons on two continents).

## Why

- The council (`docs/research/2026-11-16-solomon-ideas-council.md`, I5) asked for Protomaps extracts per region first and our topo pipeline only when buyers ask for contours and flood zones elsewhere. One `pmtiles extract` per region needs no Planetiler run, and the same build as the world overview keeps the two layers consistent.
- z15 matches what the Protomaps build has and what street-level maps elsewhere show. North Carolina is 899 MB at z15; z13 would save little for a state and lose buildings.
- GeoNames `allCountries` covers every country with one file and one license already credited for the world list. The feature list is what someone looks for on a map in an emergency, kept to a size a state can carry (North Carolina: 58,953 places, 7.8 MB). OSM POIs would need a Geofabrik extract for every region; the tiles already draw them.
- Road graphs only for US states (and New Zealand, which is small): `fast_paths` holds the graph in memory, and one state (North Carolina 219 MB) is the most an 8 GB laptop should load (`docs/decisions/2026-11-14-directions-road-graph-and-ch.md`). A continent's graph does not fit.
- Credits in the region file: an update file adds files and does not edit shared ones, so a credits file per region keeps every add-on credited however it arrived.

Alternatives that lost: one region pack per country (hundreds of entries and borders that do not match how people travel), our topo pipeline per state (weeks of work, contours and FEMA layers that US-only data allows anyway), z13 add-ons (no buildings), GeoNames per-country files (miss the other side of a border inside a region box).

## Follow-up

- W2 packs `map-<id>` add-ons from these folders.
- Add-on extract hashes are recorded, not pinned. A release that ships add-ons should list the hashes it shipped.
- GeoNames hospital entries in the US come from old GNIS records and some are closed. Builds with an OSM extract now take hospitals from OSM instead, and GNIS names marked "(historical)" are dropped (`docs/decisions/2026-11-16-addon-safety-places-from-osm.md`).
