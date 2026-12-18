# Offline maps

Every sold stick carries three map packs (`docs/decisions/2026-12-02-north-america-map-on-every-stick.md`): a world overview to zoom 8, North America to zoom 13 ("North America", below), and a topo map of Buncombe County, NC, to zoom 13: roads, places, land cover, water, hillshade, contour lines, a few overlays (FEMA flood zones, shelter sites, hospitals, water sources), and directions by road (car and on foot). Region add-ons add other regions to zoom 15. Every map has place search, the user's pins, a ruler, and "Ask about this spot". The map overzooms past each pack's max zoom. There is no GPS and no satellite imagery. Nothing is downloaded at run time.

![Map page](maps-screenshot.png)

## Files on the stick

```
maps/
├── basemap-<region>.pmtiles     OSM vector tiles (Planetiler, profile below)
├── hillshade-<region>.pmtiles   Terrain-RGB elevation, z5 to z13 (raster PNG)
├── contours-<region>.pmtiles    40 ft lines, 200 ft index lines (vector)
├── overlays-<region>.pmtiles    flood_zones, shelters, hospitals, water_sources, water_bodies (vector)
├── gazetteer-<region>.sqlite    place names, SQLite FTS5
├── roads-<region>.bin           road graph for directions (car and foot contraction hierarchies)
├── region-<region>.json         display name, build date, credits, sizes, build notes
└── ATTRIBUTION.md               data credits
```

Several regions can sit side by side; the app lists every `<kind>-<region>` file it finds. Pins and the "I'm here" spot are in `data/pins.json` (atomic writes, see `crates/maps/src/pins.rs`).

### Vector layers

| File | Layer | Features and attributes |
|---|---|---|
| basemap | `earth` | land polygons (Natural Earth 10m, or OSM land polygons when available) |
| basemap | `water` | lakes and rivers as polygons, waterways as lines; `kind`, `name` |
| basemap | `landcover` | forest, grass, wetland, rock, farmland; `kind` |
| basemap | `landuse` | residential, industrial, parks, protected areas, cemeteries; `kind`, `name` |
| basemap | `roads` | motorway to residential from z5 to z12, service roads, tracks, trails at z13; `kind`, `name`, `ref`, `link`, `bridge`, `tunnel` |
| basemap | `places` | city, town, village, hamlet, suburb, neighbourhood, locality; `kind`, `name`, `population` |
| basemap | `pois` | hospital, pharmacy, fuel, police, fire_station, shelter, assembly_point, drinking_water, water_point, water_tank, spring, water_well, peak (the raw OSM tag value); `kind`, `name`, `ele`. The UI labels only `drinking_water` as "Drinking water (as mapped)"; water points, tanks, wells, and springs say "may not be drinkable" |
| contours | `contours` | `ele_ft` (integer), `idx` (true every 200 ft); index lines from z10, all lines from z12 |
| overlays | `flood_zones` | FEMA NFHL special flood hazard areas; `kind` = `1pct`, `floodway`, or `0.2pct`; `zone` |
| overlays | `shelters` | FEMA National Shelter System sites and OSM shelters; `name`, `source`, `capacity` |
| overlays | `hospitals`, `water_sources`, `water_bodies` | from OSM; `kind`, `name`, `source`. `water_sources` kinds: `drinking_water` (`amenity=drinking_water`, or `drinking_water=yes` on a well, tap, tank, water point, or spring), `water_source` (wells, tanks, water points without that tag), `spring` |

No buildings and no administrative boundaries.

## Building a region

Install the tools (macOS):

```
brew install gdal osmium-tool tippecanoe pmtiles openjdk@21
```

Then, from the repo root:

```
cargo run --release -p map-build -- \
  --region buncombe-nc --name "Buncombe County, NC" \
  --bbox=-82.95,35.38,-82.2,35.88 \
  --pbf tools/map-build/out/downloads/north-carolina-latest.osm.pbf \
  --java /opt/homebrew/opt/openjdk@21/bin/java
```

Downloads and intermediates go to `tools/map-build/out/` (gitignored); the pack goes to `dev-stick/maps/` (`--out` to change). The Planetiler jar and Natural Earth land are downloaded on first use. `--steps basemap,contours` reruns only some steps; each reads the earlier steps' files from `tools/map-build/out/<region>/`.

| Step | What it does |
|---|---|
| `clip` | `osmium extract` the Geofabrik extract to the bbox |
| `basemap` | clip land polygons with `ogr2ogr`, then Planetiler `generate-custom` with `tools/map-build/profile/prepstick.yml`, max zoom 13 |
| `dem` | USGS 3DEP 1/3 arc-second 1x1 degree tiles from `prd-tnm.s3.amazonaws.com`, read in place with GDAL `/vsicurl/`, clipped to the bbox plus 0.03 degrees |
| `contours` | resample to about 20 m, convert to feet, `gdal_contour -i 40`, mark 200 ft index lines, `tippecanoe` z10 to z13 |
| `terrain` | per zoom, `gdalwarp` to the Web Mercator tile grid, encode Terrain-RGB PNG tiles in Rust, write MBTiles, `pmtiles convert` |
| `osm` | `ogr2ogr` with `tools/map-build/profile/osmconf.ini`: named and POI points and areas as GeoJSON |
| `overlays` | FEMA NFHL flood zones and FEMA NSS shelter sites (ArcGIS REST, paged), OSM hospitals, shelters, water; `tippecanoe` z8 to z13 |
| `gazetteer` | classify OSM features (and FEMA shelter sites) into kinds and write the FTS5 file |
| `roads` | `osmium tags-filter w/highway`, `osmium add-locations-to-ways -f opl`, then split ways at junctions and prepare car and foot contraction hierarchies in Rust (`fast_paths`); writes `roads-<region>.bin` |
| `manifest` | `region-<region>.json` with sizes and build notes, and `ATTRIBUTION.md` |

A source that cannot be reached is skipped and noted in `region-<region>.json` (`notes`). HIFLD Open is no longer online, so hospitals come from OSM.

## World overview

Every stick also carries a world overview pack, so the map is never blank past the edge of the detailed region:

```
maps/
├── basemap-world.pmtiles     Protomaps basemap, z0 to z8 (561 MB)
├── gazetteer-world.sqlite    GeoNames cities500, FTS5 (27 MB, 237,105 places)
└── region-world.json         "schema": "protomaps", "overview": true, sources and hashes
```

It shows land, water, land cover, borders, main roads, and place labels. Labels use the English name, or the local name when it is in Latin script; other names are left blank because the glyphs on the stick are Latin only. There is no terrain, no POIs, no flood zones, and no road graph. The UI draws it first, so a detailed region covers it where both exist, and opens the map on the detailed regions.

Build it (needs `pmtiles` and `unzip`):

```
cargo run --release -p map-build -- world
```

| Step | What it does |
|---|---|
| `basemap` | `pmtiles extract https://build.protomaps.com/<build>.pmtiles --maxzoom=8` (range requests, about 560 MB transferred). The build is pinned in `tools/map-build/src/world.rs` (`PROTOMAPS_BUILD`, now `20261115`); its `builds.json` entry (size, MD5, BLAKE3, schema version) is saved with the pack and the extract's SHA-256 is recorded and, for the pinned build at zoom 8, checked against `PROTOMAPS_EXTRACT_SHA256` before install. Protomaps deletes daily builds after a few weeks, so the extract is cached in `tools/map-build/out/world/`; `--build YYYYMMDD` picks another build |
| `gazetteer` | GeoNames `cities500.zip`, `admin1CodesASCII.txt`, `countryInfo.txt`: populated places become `city`, `town`, `village`, or `suburb` by feature code and population, with `area` = region and country. Historical and abandoned places are left out. Bigger places rank higher |
| `manifest` | `region-world.json` and `ATTRIBUTION.md` (the world credits after the regional ones). `basemap` and `gazetteer` also write `region-world.json` (through a `.part` file and a rename) before installing their files, so the world files never sit on the stick without the file that marks them as the overview |

Existing files in `--out` are not replaced without `--force`.

How the app treats it (`crates/maps`): it is a region pack with `overview: true`. Place search and `find_place` list regional matches first, then world ones (marked "world map only", with their area). "Ask about this spot" outside every detailed region says "No detailed map here. The world map shows towns and main roads only.", lists only world-list towns, and does not check flood zones. Directions to or from such a point return `no_detail` with the same words, and `find_place` from such a point ("I'm here" or a `near` town) says so and that places from a detailed region are far away. Near a point, regional matches stay nearest first; only world matches put exact names first (`docs/decisions/2026-11-16-place-order-near-a-point.md`). Pins and "I'm here" can go anywhere on the world map.

Decisions: `docs/decisions/2026-11-16-world-overview-and-map-budget.md`, `2026-11-16-protomaps-world-source.md`, `2026-11-16-geonames-world-gazetteer.md`.

## Region add-ons

Street-level maps for more of the world come as region add-ons, cut from the Protomaps build pinned in the catalog (`protomaps_build`, now `20261201`; the world overview keeps its `20261115` extract, `docs/decisions/2026-12-02-protomaps-build-20261201.md`). One add-on is the update component `map-<id>` (packed by `make-update` as `PrepStick-addon-map-<id>-<version>.prepstick-update`: `scripts/make-update.sh VERSION`, which reads every catalog region from `tools/map-build/out/addons/maps` by default and puts each region in the image with `make-stick.sh --region-addons`) and holds:

```
maps/
├── basemap-<id>.pmtiles     Protomaps basemap, z0 to z15 or the region's own max zoom (roads, paths, buildings, land use, POIs)
├── gazetteer-<id>.sqlite    GeoNames allCountries cut to the region, plus OSM safety places, FTS5
├── roads-<id>.bin           road graph for directions (US states and New Zealand)
└── region-<id>.json         "schema": "protomaps", "overview": false, boxes, sources, credits_md
```

The catalog `tools/map-build/regions.json` lists the 15 world regions and the 50 US states, with their boxes and measured sizes (`docs/decisions/2026-11-16-region-catalog.md`). Ids are world region names (`new-zealand`, `uk-ireland`) and `us-<postal code>` for states (`us-nc`).

```
cargo run --release -p map-build -- extract-region --list
cargo run --release -p map-build -- extract-region us-nc --roads
cargo run --release -p map-build -- extract-region new-zealand --roads
cargo run --release -p map-build -- extract-region uk-ireland           # no extract: GeoNames only
cargo run --release -p map-build -- extract-region --measure          # rewrite the catalog sizes
```

Needs `pmtiles`, `unzip`, and for `--roads` or `--pbf` `osmium` and GDAL's `ogr2ogr`. Output goes to `tools/map-build/out/addons/maps/` (`--out` to change), intermediates and the cut tiles to `tools/map-build/out/regions/<id>/`, GeoNames and Geofabrik downloads to `tools/map-build/out/downloads/`. Existing files in `--out` are not replaced without `--force`.

| Step | What it does |
|---|---|
| `basemap` | `pmtiles extract https://build.protomaps.com/<build>.pmtiles --maxzoom=15` (or the region's `max_zoom` in the catalog: 13 for North America) with `--bbox` (one box) or `--region` (a MultiPolygon of the boxes). The cut is cached by build, zoom, and a hash of the boxes; its SHA-256 is recorded |
| `gazetteer` | GeoNames `allCountries.zip` (420 MB), read as a stream from `unzip -p` (about 9 s for 13.5 million lines), cut to the boxes: towns, hospitals, clinics, fire and police stations, schools, airports, huts, camps, lakes, springs, wells, streams, waterfalls, glaciers, peaks, passes, islands, beaches, parks. Historical and abandoned features are left out, by code and by GNIS names marked "(historical)". With an OSM extract (`--roads` or `--pbf`), hospitals, clinics, pharmacies, gas stations, police and fire stations, shelters, and drinking water come from it instead (the topo packs' tag rules, about 45 s for a state); without one, `region-<id>.json` says `"safety_pois": false` |
| `roads` | with `--roads` or `--pbf <file>`: the Geofabrik extract named in the catalog (or the file), clipped to the boxes with `osmium extract`, then the same contraction hierarchy step as the topo regions. Every road network with at least 1,000 edges and 1% of the edges is routable, so both of New Zealand's main islands are (`docs/decisions/2026-11-16-routable-island-networks.md`) |
| `manifest` | `region-<id>.json` and `ATTRIBUTION.md` for the output folder |

Every step records its sources and writes `region-<id>.json` before it installs its file, so the tiles never sit in `maps/` without the file that says they are in the Protomaps schema and names their credits. The region file lists only the sources of files that are in the output folder.

How the app treats an add-on: it is a detailed region like a topo pack, so its places come before world ones in search, "Ask about this spot" lists its places, and directions work where it has a road graph. "Detailed" means inside one of its `boxes`. The map draws the world overview, then the add-ons (those with fewer zoom levels first, so North America is under the z15 add-ons), then the topo regions on top. It has no hillshade, contour lines, or flood zones; the layer toggles for hospitals, shelters, water sources, and other places work on its POIs. In an add-on built without an OSM extract (`safety_pois: false`), `find_place` from a point there and "Ask about this spot" add a note that its place list has few or no hospitals, pharmacies, or shelters, so one listed far away may not be the nearest (`docs/decisions/2026-11-16-addon-safety-places-from-osm.md`). `ATTRIBUTION.md` as served by the app also lists each add-on's credits from its `credits_md`, so an add-on added by an update file is credited without changing the shared file.

Samples built 2026-11-17 UTC (Protomaps build 20261115, GeoNames downloaded 2026-11-17, Geofabrik North Carolina 2026-11-06 and New Zealand 2026-11-17; `map-build` records UTC dates), tested on a fixture stick beside the Buncombe topo pack and the world overview: `find_place` for a hospital or pharmacy from Christchurch and Raleigh lists places within 1 km, and directions work from Christchurch, Dunedin, Wellington, and Raleigh:

| Add-on | basemap | gazetteer | roads | total |
|---|---|---|---|---|
| `us-nc` North Carolina | 900 MB | 8.0 MB (54,093 GeoNames places and 7,244 OSM safety places, including 184 hospitals and 589 pharmacies) | 219 MB (2.06 million junctions, built in 84 s) | 1.13 GB |
| `new-zealand` New Zealand | 635 MB | 5.9 MB (42,911 GeoNames places and 5,726 OSM safety places, including 238 hospitals and 755 pharmacies) | 108 MB (1.00 million junctions, built in 51 s) | 750 MB |

Decision: `docs/decisions/2026-11-16-region-addons.md`.

## North America

Every sold stick carries a map of North America to zoom 13 (`docs/decisions/2026-12-02-north-america-map-on-every-stick.md`). It is the catalog region `north-america`, built like any region add-on, and in update files it is the optional add-on `map-north-america` (not part of the full file).

```
maps/
├── basemap-north-america.pmtiles     Protomaps basemap, z0 to z13, one file of 8,996,928,600 bytes
├── gazetteer-north-america.sqlite    GeoNames allCountries cut to the boxes, 273,145,856 bytes, 1,772,513 places
└── region-north-america.json         "schema": "protomaps", component map-north-america, max_zoom 13, boxes, sources, credits_md
```

About 9.3 GB in all. Built 2026-12-02 with `cargo run --release -p map-build -- extract-region north-america` (no `--roads`: there is no OpenStreetMap extract for a continent in the build):

- Basemap: Protomaps build `20261201` (basemap schema 4.15.2; the archive's metadata gives OpenStreetMap data as of 2026-12-01 04:00 UTC), 15,802,236 tiles in 5,022,713 entries, SHA-256 `34063b24da1733c10d1565f406e62d8bb3b6073df782a503dde423b632b2edfb`. Every directory of the cut is checked against its header before it is kept. The app reads it with HTTP range requests and never reads it whole.
- Place search: GeoNames `allCountries.zip` downloaded 2026-12-02, with the `places_kind_lat` index (`docs/decisions/2026-12-02-gazetteer-place-index.md`), SHA-256 `3b71afb12c8fb0b5bc0770e76cef21114d498c7a1001ca32c7c92ff988abe63c`.

Protomaps deletes daily builds after about a week, so `20261201` will not stay downloadable. The built files are the release copy: keep them. A later rebuild needs a new pin and new measurements (`docs/decisions/2026-12-02-protomaps-build-20261201.md`).

Coverage: 11 boxes, listed in `docs/decisions/2026-12-02-north-america-maps-size.md`: Alaska with the Aleutians to 180°, Canada with the Arctic islands, the lower 48 states, Hawaii, Mexico, Central America to Panama, the Caribbean and the Bahamas, Bermuda, and Greenland (two boxes split at 67°N, so Iceland is left out). The rectangles also take in small slivers outside North America: eastern Chukotka east of 180°, part of Colombia's Chocó, and the Paria and Paraguaná coasts of Venezuela.

What the map shows at zoom 13, read from real tiles of the built archive on 2026-12-02 (downtown Asheville, central Toronto, rural Kansas, Mexico City, Anchorage, Nuuk; counts on bead ps-te1.4):

- Streets, including residential streets and service roads (parking aisles, alleys, driveways), as lines. Names are on roads OpenStreetMap tags motorway to tertiary only, which in a city includes collector streets (in Toronto, Harbord Street and Dovercourt Road are labelled). Residential, service, and unclassified streets carry no name in any of the tiles checked, so they have no labels at any zoom (the map overzooms past 13).
- Footpaths, cycleways, steps, and tracks.
- Building outlines (1,883 in the central Toronto tile, 388 in downtown Asheville). Whether every building is drawn at zoom 13 was not checked.
- Named points: hospitals, schools, post offices, libraries, parks, stations, hotels. None of the tiles checked has a pharmacy or gas station point.
- Land use (parks, woods, residential and industrial areas, farmland), water, and neighborhood and town labels.

Zoom 13 adds service roads, most footpaths, and more building outlines to what zoom 12 has; residential streets are drawn from zoom 12.

What it does not have:

- No road graph, so no directions from this pack. On a sold stick, directions in North America work only in Buncombe County (the topo pack); a US state add-on adds them for its state.
- No OpenStreetMap safety places in place search (`"safety_pois": false`). Hospitals (15,054) and clinics (207) come from GeoNames; there are no pharmacies, gas stations, shelters, or drinking water. From a point that only this pack covers, `find_place` and "Ask about this spot" add the note that the place list has few or no hospitals, pharmacies, or shelters.
- No hillshade, contour lines, or flood zones (Buncombe County topo pack only), no GPS, and no satellite imagery.

How the app treats it: like any add-on (above). Add-ons with fewer zoom levels draw first, so North America sits under every z15 add-on, and the Buncombe County topo pack draws on top of both. "Ask about this spot" names the smallest region that holds the point, so a point in Raleigh with `us-nc` installed says North Carolina. Place search near a point lists the nearest matches first.

Sizes at other zooms (`pmtiles extract --dry-run` on build `20261201`, 11 boxes; without Greenland about 0.1 GB less): z12 4.3 GB, z13 9.0 GB, z14 18 GB, z15 36 GB. Why z13: `docs/decisions/2026-12-02-north-america-maps-size.md`. With `north-america` now the z13 pack, the catalog has no z15 North America add-on; whether to offer one for bigger drives is open (`docs/decisions/2026-12-02-north-america-z13-replaces-z15-addon.md`, proposed).

Speed, measured with `cargo run --release -p prepstick-server --example maps_bench -- <stick folder>` (`crates/server/examples/maps_bench.rs`: the app server in a child process, the browser's PMTiles request pattern, 6 requests at a time; "cold" means the map files were first evicted from the page cache). On the build server's disk, not on a USB stick:

| Measure | Cold | Warm |
|---|---:|---:|
| Tile request, median | 2.2 ms | 1.2 ms |
| Server start | 249 ms | 47 ms |
| "Ask about this spot", New York | 46 ms | 7 ms |
| "Ask about this spot", at sea (30°N 140°W) | 340 ms | 299 ms |
| Search "hospital" near New York | 687 ms | 37 ms |
| Search "creek" near Denver | 546 ms | 309 ms |

Server memory (RSS) peaked at 13 to 20 MB across a continent pan at z0 to z4, six z13 city pans, and a z13 pan from New York to Boston.

In a browser (headless Chrome with software GL on the build server, the app run from a scratch stick folder holding only the North America pack, 2026-12-02, bead ps-te1.2): every view drew with no errors. Time from opening the page to the first map frame, then to the map's tile requests going quiet:

| View | First frame | Tiles settled |
|---|---:|---:|
| Default view, the whole pack, first open | 1,126 ms | 2,301 ms |
| z4 over the continent | 369 ms | 765 ms |
| z13 Toronto, Denver, Mexico City, San Juan, Anchorage, Nuuk | 207 to 374 ms | 418 to 748 ms |

After 12 drags at z4 the page's JavaScript heap used 20.7 MB, and at z13 over Toronto 18.4 MB; Chrome's 9 processes together held about 490 to 510 MB (PSS). A real GPU, an 8 GB laptop, and Windows and macOS browsers were not tried. The same test on a real 64 GB USB 3.2 stick is a step in `docs/manual-tests.md`.

## Measured sizes

Two real 0.75 x 0.5 degree boxes (about 3,770 km² each), built 2026-11-05:

| Layer | Buncombe County, NC (mountains) | Wayne County, NC (coastal plain) |
|---|---|---|
| basemap | 5.4 MB | 3.6 MB |
| contours | 9.3 MB | 0.7 MB |
| hillshade | 17.7 MB | 5.6 MB |
| overlays | 1.1 MB | 2.4 MB |
| gazetteer | 0.14 MB (1,139 places) | 0.09 MB (534 places) |
| total | 33.5 MB | 12.3 MB |
| roads (built 2026-11-14) | 7.3 MB (71,551 junctions, 82,729 edges) | not built |

The road graph for all of North Carolina is 219 MB (2.06 million junctions, built in 5 minutes); for the ten Southeast states that scales to about 1.4 to 2.0 GB, best shipped as one file per state (`docs/decisions/2026-11-14-directions-road-graph-and-ch.md`).

Extrapolated by area, mixing the two per-km² rates (see `docs/decisions/2026-11-05-maps-dev-region-and-size-estimate.md`): a ten-state Southeast pack is about 5 GB (3.6 GB if all flat, 9.9 GB if all mountains); the continental US is about 38 to 42 GB, which does not fit next to the models and the Full library on a 64 GB stick without cutting hillshade detail.

## How the app uses it

- Server (`crates/server/src/maps_api.rs`): serves `maps/*.pmtiles` with HTTP range requests behind the session check, lists regions, searches places, and stores pins. API: `docs/api.md` "Maps".
- Crate (`crates/maps`): reads PMTiles headers, the gazetteer (safe FTS5 queries), pins, and the `find_place` tool.
- Chat: `find_place(query, near?)` returns up to five matches with straight-line distances; the stream sends `show_place` and the answer gets a "Show <name> on the map" link. With a road graph, `get_directions(to, from?, profile?)` routes from the "I'm here" spot (or a named start) to the quickest of the three nearest matches and returns distance, time, steps, and the closure notice; the answer gets "Show the route to <name> on the map".
- Directions (`crates/maps/src/roads.rs`, `GET /api/maps/route`, `ui/src/lib/directions.ts`): the "Directions" button (shown when a region has `roads-<region>.bin`) opens a panel with a fixed notice that roads may be closed or damaged after a disaster and the directions do not know it. Start and destination each come from place search, "I'm here", or "Pick on map"; right click or long press also offers "Directions from here" and "Directions to here". Car or Walk, Swap, Clear. The route is drawn on the map with its start and end, the summary gives distance and time, and the step list (street names, turn directions, step distances) can be stepped through with Previous and Next or by tapping a step, which moves the map there. When a picked point is 30 m or more from a road, the panel says how far. The graph loads on the first route request and stays in memory (26 MB for Buncombe County). There is no live GPS: phones reach the app over plain `http://` on Wi-Fi, which browsers do not treat as a secure context, so they refuse geolocation (`docs/decisions/2026-11-14-directions-no-live-gps.md`). Not modelled: turn restrictions, gates, ferries, traffic, closures.
- Ruler (`ui/src/lib/measure.ts`): "Measure", then tap or click points; the bar shows the straight-line total in miles and km (feet and metres under 0.1 mi), with Undo, Clear, and Done. Each point is labelled with the running total. It works the same with a mouse and on a touch screen.
- Ask about this spot (`ui/src/lib/spot.ts`): right click, or long press (550 ms) on a touch screen, opens a menu: Ask about this spot, Measure from here, Drop a pin here, I'm here. "Ask about this spot" zooms to at least z13, waits for the tiles, and collects map facts: coordinates and region; elevation from the Terrain-RGB tiles; FEMA flood zones holding the point (point in polygon over the loaded `flood_zones` features, so the answer can say "not inside a mapped flood zone" only when the layer is there); named parks, forests, and water holding the point (basemap `landuse` and `water`); hospitals, shelters, water sources, and other POIs drawn within 10 px; and from `GET /api/maps/spot` the nearest places of any kind within 8 km and the nearest settlement, hospital, shelter, drinking water, fire station, police, and pharmacy with straight-line distance and compass direction. The panel lists the facts and a question box; "Ask in a new chat" sends the question followed by "Map facts for this spot" as the first message, so the user sees exactly what the model got. The map system prompt tells the model to answer only from those facts and the library.
- UI (`ui/src/pages/MapPage.svelte`, `ui/src/lib/mapstyle.ts`): MapLibre GL JS and the `pmtiles` protocol, bundled from npm and loaded only when the map page opens. The style is built in code for light and dark themes. Glyphs are Noto Sans PBFs (Regular, Medium, Italic; ranges 0-255, 256-511, 8192-8447) in `ui/public/glyphs/`. No sprites: POIs are circles. Elevation under the cursor is read from the Terrain-RGB tiles. "© OpenStreetMap contributors" stays visible in the corner.

## Credits

- OpenStreetMap data: © OpenStreetMap contributors, ODbL 1.0.
- USGS 3DEP elevation: public domain.
- FEMA NFHL and National Shelter System: public domain.
- Natural Earth: public domain.
- Protomaps basemap (world overview, North America, and region add-on tiles, from OpenStreetMap and Natural Earth): ODbL 1.0 for the OSM data.
- GeoNames (world place search, and place search in region add-ons): CC BY 4.0.
- ESA WorldCover 2020 (land cover on the world map to zoom 7, through the Daylight landcover theme in the Protomaps basemap): CC BY 4.0, contains modified Copernicus Sentinel data.
- Noto Sans glyphs: SIL Open Font License 1.1.
- MapLibre GL JS and PMTiles: BSD-3-Clause. Planetiler (build only): Apache 2.0.

The full ODbL 1.0 text ships on every stick as `licenses/OpenStreetMap-ODbL-1.0.txt`. The About page shows the map credits under "Map sources and licenses": `maps/ATTRIBUTION.md` plus each add-on's `credits_md` (`attribution_md` from `GET /api/maps`), so the North America pack is credited there with its build, zoom, and sources. The reasoning, with the license quotes: `docs/decisions/2026-12-02-north-america-maps-licensing.md`.

Packs built before commit `c830182` (2026-12-02) carry the older credit text, without the ODbL license link and the GeoNames "as is" notice. That includes the `us-nc` and `new-zealand` samples above and the world overview's section of `ATTRIBUTION.md`: rerun their `manifest` step before a release.

Each pack's credits end with "How these files were made", the method the ODbL 1.0 asks for in section 4.6: the `map-build` command, the Protomaps build and the boxes and zoom it was cut to, with sizes and hashes, the GeoNames file and filter, and the steps for any OSM safety places and road graph (commit `e94b21b`; topo packs get a fixed paragraph). Packs built before that commit lack it, so the same rebuild applies.
