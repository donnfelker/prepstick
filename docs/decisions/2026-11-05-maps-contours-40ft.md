# Contours at 40 ft with 200 ft index lines

- Date: 2026-11-05
- Status: accepted

## Decision

Contours come from the same 3DEP DEM resampled to about 20 m, converted to feet, and traced with `gdal_contour -i 40`. Every line has `ele_ft` (integer) and `idx` (true at multiples of 200 ft). Tippecanoe writes index lines from z10 and all lines from z12 to z13, with `--simplification=4` and no feature or tile size limits.

## Why

40 ft and 200 ft match the USGS topo map practice the spec asks for. The 20 m grid gives smoother lines than the 10 m source and is still finer than a z13 pixel (about 15 m here). Dropping features to meet a tile size limit would leave gaps in contour lines.
