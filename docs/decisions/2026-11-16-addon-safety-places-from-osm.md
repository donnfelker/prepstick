# Region add-ons take safety places from OpenStreetMap

- Date: 2026-11-16
- Status: accepted

## Decision

When an add-on build has an OpenStreetMap extract (`--pbf <file>`, or `--roads` with the catalog's Geofabrik extract), its gazetteer takes hospitals, clinics, pharmacies, gas stations, police and fire stations, shelters, and drinking water from that extract, with the same GDAL OSM driver run and the same tag rules as the topo packs (`tools/map-build/src/osm.rs`, `classify`). GeoNames entries of those kinds are then left out, and the rest of the gazetteer (towns, peaks, lakes, schools, parks) still comes from GeoNames.

Without an extract, the gazetteer is GeoNames only and `region-<id>.json` says `"safety_pois": false`. The app then adds a note to `find_place` results from a point in that region, and to "Ask about this spot" there (the spot `notice`): the place list has few or no hospitals, pharmacies, or shelters, so one listed far away may not be the nearest. A point that is also inside a region with OSM places (a topo pack inside a state add-on) gets no note.

GeoNames features whose name or ASCII name holds "(historical)" are left out in every build. GNIS records for closed hospitals and schools keep a current code (`S.HSP`, `S.SCH`) and say "(historical)" only in the name.

`--pbf` now also adds the roads step to the default steps, as the docs said.

## Why

- GeoNames has almost none of the places the model is told to look up: the North Carolina sample had 1 police entry and no pharmacies, fuel, shelters, or drinking water, and New Zealand had 2 hospitals in the whole country. `find_place "nearest hospital"` near Christchurch returned Nelson, about 250 km away, while the map drew the city's hospitals from the tiles.
- The OSM extract is already downloaded for a state's road graph, and the POI step on all of North Carolina takes about 40 seconds.
- The note keeps the model from calling a far match the nearest one in a region built without an extract.

Alternatives that lost: reading POIs out of the Protomaps tiles (the tiles keep only some tags and drop POIs at low zooms, so the list would depend on tile zoom rules), keeping GeoNames hospitals beside OSM ones (duplicates, and the closed GNIS records), and requiring an extract for every add-on (Geofabrik's world region files do not line up with the catalog's boxes; that can come later).

## Follow-up

- World regions in the catalog have no Geofabrik entry; a later pass can add the country extracts that match their boxes so every add-on gets OSM safety places.
