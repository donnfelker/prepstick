# Map dev region and size estimate

- Date: 2026-11-05
- Status: accepted

## Decision

Build one small real region end to end for development: a 0.75 x 0.5 degree box around Buncombe County, NC (`buncombe-nc`, bbox -82.95,35.38,-82.2,35.88, about 3,770 km², Blue Ridge mountains around Asheville). Measure a second box of the same size in flat country (Wayne County, NC, coastal plain) for size only. Do not build the Southeast US yet.

Measured (bytes):

| Layer | buncombe-nc (mountains) | wayne-nc (flat) |
|---|---|---|
| basemap | 5,366,756 | 3,624,245 |
| contours | 9,251,557 | 699,419 |
| hillshade | 17,656,491 | 5,550,495 |
| overlays | 1,063,853 | 2,367,159 |
| gazetteer | 143,360 | 90,112 |
| total | 33,482,017 | 12,331,430 |

Method: per-km² rate for each layer from each box (mountain 8.9 MB, flat 3.3 MB per 1,000 km²), times land area, mixing the two rates by the share of hilly or mountain terrain. Southeast US = AL, FL, GA, KY, MS, NC, SC, TN, VA, WV, about 1.12 million km². Continental US about 8.08 million km².

| Region | all flat | mix | all mountains |
|---|---|---|---|
| Southeast (25% mountains) | 3.6 GB | 5.2 GB (basemap 1.2, contours 0.8, hillshade 2.5, overlays 0.6) | 9.9 GB |
| Continental US (35% mountains) | 26 GB | 42 GB (hillshade 21, basemap 9, contours 8, overlays 4) | 72 GB |

## Why

Contours and hillshade depend on relief, and the basemap on road density, so one box alone would mislead; a mountain box and a flat box bound the answer. The Southeast estimate fits the plan's 3 to 7 GB map budget. The continental US does not fit on a 64 GB stick next to the models and the Full library. Low zoom tiles are a small fixed cost, so area scaling slightly overstates small regions and is close for large ones. Urban areas raise the basemap rate and coastal Florida raises the flood overlay rate; neither is in the samples.

## Follow-up

Hillshade is the largest layer. If a bigger region is needed: stop Terrain-RGB at z12 (z13 is about 70% of its tiles; MapLibre overzooms), or use lossless WebP. Measure a real multi-state build before choosing the stick layout.
