# Terrain-RGB tiles encoded in map-build

- Date: 2026-11-05
- Status: accepted

## Decision

`hillshade-<region>.pmtiles` holds Mapbox Terrain-RGB PNG tiles, 256 px, z5 to z13, from the USGS 3DEP 1/3 arc-second DEM. For each zoom, `gdalwarp` resamples the DEM onto that zoom's exact Web Mercator tile grid (bilinear at z12 and up, average below), in windows of at most 16 x 16 tiles. `map-build` (Rust, `png` crate) encodes the tiles, writes MBTiles, and `pmtiles convert` makes the PMTiles file. Heights are rounded to whole metres before encoding. Pixels outside the DEM get the mean height of their window. The same file drives MapLibre's hillshade layer and the elevation readout under the cursor.

## Why

rio-rgbify needs a Python stack, and `gdal2tiles` cannot encode Terrain-RGB. Resampling the float DEM per zoom, then encoding, avoids averaging encoded RGB values. Whole metres keep the format standard and compress much better than 0.1 m steps. Filling gaps with the encoding's zero value (-10,000 m) would draw cliffs at the region edge.

## Follow-up

Lossless WebP or stopping at z12 would cut the largest layer (see the size estimate record).
