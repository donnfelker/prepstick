# Map water labels say what the data knows; assembly points are not shelters

- Date: 2026-11-05
- Status: accepted

## Decision

- **Drinking water** is only `amenity=drinking_water`, or `drinking_water=yes` on a water feature (well, tap, tank, water point, spring). The UI calls it "Drinking water (as mapped)", and `find_place` tells the model "drinking water (as mapped)".
- **Wells, water tanks, and water points** without that tag are a new kind, `water_source`, labeled "Water source (may not be drinkable)". Springs say "Spring (may not be drinkable)". They stay in the water overlay and the "Water sources" layer.
- **Assembly points** (`emergency=assembly_point`) are a new kind, `assembly_point`, labeled "Assembly point". They are no longer drawn or searched as shelters; on the basemap they sit with "Other places".
- The map credit line in the UI comes from each region's `region-<id>.json` `attribution` list (written by `tools/map-build`), not a string in the UI.
- `dev-stick/maps` gazetteer and overlays were rebuilt (`--steps osm,overlays,gazetteer,manifest`, 10 s): Buncombe County now has 10 drinking water places, 1 water source, 4 springs. The basemap tiles keep raw OSM tag values as `kind`, so only the UI labels changed for them.

## Why

The old classifier mapped `emergency=water_tank` and `man_made=water_well` to drinking water and `emergency=assembly_point` to shelter. On a stick meant for emergencies, a map that calls an untested well "Drinking water" or a parking lot meeting point "Shelter" makes a safety claim the data does not support. OSM tags say what is there, not whether the water is safe, so even tagged drinking water says "as mapped".
