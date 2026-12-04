# Gazetteer place index, and nearest matches first near a point

- Date: 2026-12-02
- Status: accepted

## Decision

1. `GazetteerWriter::finish` adds an index to every new `gazetteer-<region>.sqlite`: `CREATE INDEX places_kind_lat ON places(kind, lat, lon)`. `Gazetteer::nearest` uses it when the file has it: it searches boxes of growing size around the point (half-heights of 0.05, 0.2, 0.8, 3.2, 12.8 degrees of latitude, then the whole file) and stops once the last of the nearest places in the box is closer than the box edge, so the answer is the same as a full scan. A query for any kind asks for each kind in the file in turn, so the index is used. Files without the index (every pack built before this record) are scanned in full, as before. Nothing else in the file changes, and older launchers read the new files.
2. Place search near a point (`find_place` with `near` or "I'm here", and the map's search box) takes the regional matches nearest the point (up to 400 per gazetteer), not the 400 best text matches. The world overview's matches are unchanged.
3. "Ask about this spot" names the most specific region holding the point (the smallest box; when two boxes are the same size, as North America's Hawaii box and the Hawaii add-on's are, the region with less area in all), and the safety-place notice comes from that region too.
4. The "nearby" list of "Ask about this spot" searches only 0.1 degrees around the point (0.5 degrees for the world list's nearest town outside every region), since it keeps only places within 8 km (50 km). The nearest place of each group (settlement, hospital, and so on) is still searched without a limit.

## Why

The North America pack (`docs/maps.md`, epic ps-te1) puts millions of GeoNames places in one gazetteer. Measured on a synthetic gazetteer of 2,000,000 places spread over the North America boxes with GeoNames-like kinds (`crates/maps/src/scale_tests.rs`, `continent_gazetteer_timings`, release build, warm page cache, on the build server, 2026-12-02):

| | Without the index | With the index |
|---|---|---|
| File size | 157.8 MB | 223.8 MB |
| "Ask about this spot" (8 nearest-place queries) | 2,300 to 2,900 ms | 3 to 9 ms |
| Search "creek" near a point | 1,098 ms (before change 2) | 360 ms |
| `find_place` "hospital" near Asheville | a hospital 60 km away | the planted one, 2.5 km away |

A full scan was fine for a county or a state (us-nc has about 61,000 places) but not for a continent, and a USB stick on a slower laptop is slower than the build server. Before change 2, with 1,500 hospitals whose names say "Hospital", the nearest hospital, named "Mission Health", was not among the 400 best text matches, so it was never shown (`nearest_of_many_matches_is_found`).

Alternatives that lost:

- An SQLite R*Tree table: bigger than a B-tree index for points, and the kind filter would still need a join.
- An index on `(lat, lon)` only: the kind queries ("nearest hospital") would read every place in the band and look each row up for its kind.
- Rebuilding old files: not needed, they keep working and are small.

The index adds about 42% to the gazetteer file on the synthetic set.

The real `gazetteer-north-america.sqlite` (GeoNames allCountries downloaded 2026-12-02, the 11 North America boxes) holds 1,772,513 places in 273,145,856 bytes; without the index it is 214,564,864 bytes, so the index adds 58.6 MB (27%). Measured through the app server with `crates/server/examples/maps_bench.rs` on the build server, the page cache emptied of the map files first for "cold":

| | Cold | Warm |
|---|---|---|
| Server start, maps open | 249 ms | 47 ms |
| "Ask about this spot", New York | 45.7 ms | 7.0 ms |
| "Ask about this spot", Anchorage | 4.5 ms | 5.8 ms |
| "Ask about this spot", at sea (30 N, 140 W, inside a North America box) | 340 ms | 299 ms |
| Search "hospital" near New York | 687 ms | 37 ms |
| Search "creek" near Denver (319,799 streams in the file) | 546 ms | 309 ms |
| Search "Toronto" | 14.4 ms | 2.6 ms |

Change 4 came from a review: with no place within about 3 degrees, the "nearby" query for any kind widened to the whole file once per kind. A USB stick on a slower laptop is slower than the build server, so these are lower bounds.

## Follow-up

- A near-point search for a word that matches hundreds of thousands of places ("creek") sorts all of them by distance: about 0.3 s warm on the build server. If that is too slow on a stick, search the nearest boxes first, as `nearest` does.
