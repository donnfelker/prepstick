# Offline directions: road graph from OSM, contraction hierarchies in Rust

- Date: 2026-11-14
- Status: accepted; the rule that only the largest network is snapped to is superseded by `2026-11-16-routable-island-networks.md`

## Decision

Directions run inside the app server in Rust, with no sidecar and no JVM.

- Build (`tools/map-build`, step `roads`): `osmium tags-filter w/highway` on the region's clipped extract (the same `region.osm.pbf` the basemap uses), then `osmium add-locations-to-ways -f opl`. The OPL text is read in Rust into `prepstick_maps::roads::RoadBuilder`, which classifies each way, splits ways at junctions (a node used by two ways, a way's ends, and the middle of a closed way), and prepares one contraction hierarchy per profile with `fast_paths` 1.0 (MIT or Apache-2.0). The result is `maps/roads-<region>.bin`: the magic `PSROADS1`, then gzip of a `postcard` body (junction coordinates and edge geometry delta-coded in 1e-6 degrees, edges with length, travel time per profile, street label, class, and flags, the street label table, and the two hierarchies in fast_paths' 32-bit form).
- Profiles. Car: OSM `highway` motorway to service (`service=driveway`, `parking_aisle`, `drive-through`, `emergency_access` left out), speeds by class (motorway 105 km/h down to service 20 km/h) or `maxspeed` when it parses (mph or km/h), 30 km/h cap on unpaved surfaces, one-way rules (`oneway=yes/-1`, motorways and roundabouts implied, reversible ways left out), `access=no/private` left out unless a motor vehicle tag allows it. Foot: every class except motorways, 5 km/h (4 on tracks and trails, 2.5 on steps), both directions, `foot=no/private` left out. Edge weights are travel time in tenths of a second.
- Only the largest connected network per profile is snapped to, so a start never lands on an island (a parking lot or a road cut off by the region edge). Snapping uses a 0.005 degree grid and the nearest point on any usable edge, up to 3 km; farther is an error ("more than 3 km from any road").
- Query: one many-to-many CH search from the start edge's two ends (weighted by the part of the edge left to drive) to the end edge's two ends, plus the direct ride along one edge when both points are on it. Steps group consecutive edges by street label (same name with other route numbers counts as the same road), name the turn from the bearing change (straight under 25 degrees, slight to 60, turn to 140, sharp to 170, U-turn above), say "Take the ramp" for unnamed links, and end with "Arrive", saying how far the destination is from the road when that is 30 m or more.
- The graph loads on the first route request (`Maps::road_graph`, `OnceLock`) and stays in memory. Several regions each have their own file; a route uses the first region whose graph covers both points (a route cannot cross from one region file to another).
- Not modelled: turn restrictions (fast_paths contracts a node-based graph; an edge-based graph would roughly double the size), barriers on nodes (gates, bollards), ferries, traffic, closures. Every result carries the notice that roads may be closed or damaged after a disaster and the directions do not know it.

## Measured

Buncombe County box (`buncombe-nc`, 3,770 km², mountains plus Asheville), built 2026-11-14 on an Apple Silicon Mac:

| | |
|---|---|
| Ways kept | 44,413 |
| Junctions / edges | 71,551 / 82,729 (70,168 car, 81,709 foot) |
| Largest network | 97% of car edges, 96% of foot edges |
| CH preparation | 1.0 to 2.3 s for both profiles |
| File | 7.3 MB (11.8 MB before gzip: car CH 3.5, foot CH 4.4, geometry 1.8, edges 1.5, nodes 0.3, names 0.2) |
| Load on first route | 115 ms, about 26 MB RSS |
| Query, 1,000 random pairs (mean 52 km), incl. snapping and steps | car p50 0.25 ms, p95 0.48 ms; foot p50 0.35 ms, p95 0.61 ms |
| `GET /api/maps/route` end to end (release build) | 88 ms the first time (loads the graph), then 5 to 15 ms |

All of North Carolina (Geofabrik extract, 431 MB PBF, about 126,000 km² of land), built to size the Southeast:

| | |
|---|---|
| Junctions / edges | 2,062,416 / 2,545,443 |
| CH preparation / whole step | 165 s / 292 s; peak memory 3.3 GB (osmium and the builder) |
| File | 219 MB (359 MB before gzip) |
| Load on first route | 8.7 s, about 140 MB more RSS |
| Query, routes of mean 290 km | car p95 1.4 ms, foot p95 3.1 ms |

Southeast estimate (AL, FL, GA, KY, MS, NC, SC, TN, VA, WV): scaling NC by OpenStreetMap extract size (2.74 GB of PBF, 6.4 times NC) gives about 1.4 GB of road graphs; scaling by land area (1.12 million km², 8.9 times NC) gives about 2.0 GB. Plan for 1.4 to 2.0 GB, on top of the 5.2 GB map estimate in `2026-11-05-maps-dev-region-and-size-estimate.md`.

## Why

- `fast_paths` is pure Rust, permissive, small (deps: `priority-queue`, `serde`, `log`), and fast enough: under 5 ms for a statewide route. The `cargo deny` gate passes.
- OSRM (BSD-2) and Valhalla (MIT) are C++ with their own build chains and processes per OS; GraphHopper (Apache-2.0) needs a JVM at run time. Each would be another sidecar to ship and supervise for five engine builds. A plain Dijkstra or A* needs no preparation but takes seconds on a statewide graph.
- osmium is already a build tool for the maps, and its OPL output with inline locations avoids a PBF parser in Rust.
- postcard plus gzip keeps the format a plain serde struct; gzip (flate2, already in the tree through pdf-extract) cuts the file by 38%. The CH data dominates; raw fast_paths edges store `u32::MAX` for "no shortcut", which compresses well.
- Lazy loading keeps start-up and RAM unchanged for users who never ask for directions.

## Follow-up

- A Southeast stick should ship one road file per state rather than one graph: building one graph would need an estimated 20 GB of RAM at build time (NC peaked at 3.3 GB), and loading a 1.5 GB file would take about a minute. Per-state files cannot route across state lines; a border-region overlap or a later edge-based multi-region graph could fix that.
- Loading the NC graph takes 8.7 s. A memory-mapped, uncompressed layout would make it near instant at the cost of about 60% more space; decide when a statewide pack ships.
- Turn restrictions and gates, if field tests show bad routes because of them.
