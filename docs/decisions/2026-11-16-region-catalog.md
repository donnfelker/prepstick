# Map region catalog: 15 world regions and 50 US states

- Date: 2026-11-16
- Status: accepted

## Decision

`tools/map-build/regions.json` lists every region add-on `map-build extract-region` can build: the 15 world regions Solomon's digital edition offers (North America, South America, United Kingdom and Ireland, Western Europe, Southern Europe, Central and Eastern Europe, Nordic and Baltic, Africa, Middle East, Russia and Central Asia, South Asia, East Asia, Southeast Asia, Australia, New Zealand) and the 50 US states.

- Each region is one or more boxes, `[west, south, east, north]`. No box crosses 180 degrees, so a few far islands are left out and named in the region's `note`: the Aleutians west of 170°W (North America), the Near Islands (Alaska), the Northwestern Hawaiian Islands, Chukotka east of 180°, the Chatham Islands, Svalbard.
- World region boxes are drawn by hand around the countries named in each `note`. Boxes of neighboring regions overlap at borders (Western and Central Europe, the Middle East and Africa near Sinai); a border town is in both.
- US state boxes are the bounding boxes of the Geofabrik extract polygons (`https://download.geofabrik.de/index-v1.json`, read 2026-11-16), rounded outward to 0.01 degrees. They reach a little past each border and include coastal water. Each state names its Geofabrik extract for the road graph.
- `expected_bytes` is the basemap extract at z15 from the pinned build, measured with `pmtiles extract --dry-run` (`map-build extract-region --measure`, which also fills `pbf_bytes` from the Geofabrik `Content-Length`). The catalog records the build, the zoom, and the date measured. Dates that `map-build` records (`measured` here, `built` and download dates in region files) are UTC, so a build on a US evening carries the next day's date. A new Protomaps pin is measured again.

## Why

- Matching Solomon's 15 regions answers "does it work where I live?" for every buyer at the same granularity a competitor sells, and the states let a US buyer carry street-level detail and directions for home without a continent.
- Boxes keep the catalog short and readable, and `pmtiles extract` takes them directly. Country outlines would cut smaller files at coasts and borders but need a boundary dataset and a polygon simplifier in the build.
- Measured sizes, not estimates: a dry run reads only the directories (seconds per region), so the download page can show real sizes.

Alternatives that lost: one file per country (hundreds of add-ons), boxes that cross 180 degrees (the PMTiles tools and our bounds checks assume west < east), estimating sizes from area (off by 10 times between cities and desert).
