# Basemap from a Planetiler YAML profile

- Date: 2026-11-05
- Status: accepted

## Decision

The basemap is built with Planetiler `generate-custom` and our own schema, `tools/map-build/profile/prepstick.yml`: layers `earth`, `water`, `landcover`, `landuse`, `roads`, `places`, `pois`, max zoom 13, no buildings, no administrative boundaries. POIs are limited to hospitals, pharmacies, fuel, police, fire stations, shelters (emergency and hut types only, not picnic shelters), drinking water, springs, wells, plus named peaks for the topo map. Minor roads, tracks, and trails start at z12 or z13 so they exist below the max zoom. `earth` comes from land polygons clipped to the bbox: OSM land polygons when `land-polygons-split-4326.zip` is in the downloads folder, otherwise Natural Earth 10m land (osmdata.openstreetmap.de was unreachable from this build machine).

## Why

A YAML schema keeps the layer list, filters, and zooms in one reviewed file and needs no Java code. The OpenMapTiles and Protomaps profiles carry many more layers and data sources than the spec asks for, and their POI lists cannot be narrowed by flags. Natural Earth is coarse at coastlines (about 1 km), but the dev region is inland.

## Follow-up

Before building a coastal region, download OSM land polygons so `earth` matches the coastline.
