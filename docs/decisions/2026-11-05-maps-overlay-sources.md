# Map overlay sources

- Date: 2026-11-05
- Status: accepted

## Decision

`overlays-<region>.pmtiles` has five layers: `flood_zones` from FEMA NFHL (ArcGIS REST layer 28: special flood hazard areas, floodways, and 0.2% annual chance areas; minimal hazard areas are left out), `shelters` from the FEMA National Shelter System shelter locations (layer 5) plus OSM shelters, and `hospitals`, `water_sources`, `water_bodies` from OSM. HIFLD is skipped: HIFLD Open, the planned source for hospitals and shelters, is no longer online. Each build records reached and skipped sources in `region-<region>.json` `notes`. The UI calls shelters "Shelter sites (listed; may not be open)" and the credits say flood zones can be out of date.

## Why

FEMA NFHL and NSS are public domain and answered for the dev region (1,566 flood areas, 106 shelter sites). OSM has hospitals and water sources everywhere the basemap does. A listed shelter is a pre-identified facility, not an open shelter, so the UI copy says so instead of implying safety.
