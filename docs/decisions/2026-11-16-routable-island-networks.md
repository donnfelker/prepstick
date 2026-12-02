# Road graphs route on every big network, not only the largest

- Date: 2026-11-16
- Status: accepted

## Decision

Partly supersedes the snapping rule in `docs/decisions/2026-11-14-directions-road-graph-and-ch.md`. A road graph now snaps to and routes on the largest connected network per profile and on any other network with at least 1,000 edges and at least 1% of the profile's edges (`MIN_NETWORK_EDGES`, `MIN_NETWORK_SHARE` in `crates/maps/src/roads.rs`). Smaller pieces (parking lots, roads cut off at the region edge) are still left out. A start and an end on two different networks get `no_route` ("No route found between these points"), the error that already existed for points that are not connected.

The rule is applied when a graph is built; graphs built before keep their flags, and the reader is unchanged. `car_main_share` and `foot_main_share` in the build stats are now the share of edges on routable networks.

`map-build extract-region` also clips the OSM extract to the region's boxes (`osmium extract`) before it builds the road graph and reads safety places, as the topo packs' clip step does.

## Why

The New Zealand add-on has two big road networks, the North and South Islands, joined only by ferry. With the old rule only the North Island was routable: directions from Christchurch, Dunedin, or Nelson said "The start is more than 3 km from any road on the map." With the new rule, 94.5% of New Zealand's car edges are routable, and directions work on both islands. North Carolina, rebuilt with the new rule, has 98.9% of car edges routable and a file of the same size (219 MB). Clipping keeps the Chatham and subantarctic islands (outside the catalog box) out of the graph and the place list.

Alternatives that lost: one road graph per island (more files per add-on and a choice of file at query time), and snapping to the nearest network of any size (a start on a parking lot would fail to reach anything).
