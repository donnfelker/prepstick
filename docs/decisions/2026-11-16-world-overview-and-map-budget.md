# World overview on every stick, and the map budget

- Date: 2026-11-16
- Status: accepted

## Decision

Every stick carries a world overview map pack (`maps/*-world.*`, idea I2 in `docs/plans/2026-11-16-launch-and-solomon-ideas.md`):

- Basemap: the Protomaps planet build cut to zoom 8 (land, water, land cover, borders, main roads, place labels). 561 MB.
- Place search: GeoNames cities500 as an FTS5 gazetteer. 27 MB, 237,105 places.
- Labels: the English name (`name:en`), or the local name when it is in Latin script. Other names are left blank.
- Left out: terrain, POIs, flood zones, road graph, glyphs for other scripts.

The pack is a normal region pack whose `region-world.json` says `"overview": true` and `"schema": "protomaps"`. It is not a detailed region: the UI draws it under the regional packs, search lists regional matches before world ones, and "Ask about this spot", flood zones and directions say "No detailed map here. The world map shows towns and main roads only." for a point outside every detailed region.

Map budget: the v1 plan budgeted 3 to 7 GB for maps (one region pack). The world overview adds 0.59 GB on every stick, so the budget is now the world overview (0.59 GB) plus 3 to 7 GB of detailed regions, about 3.6 to 7.6 GB. With the Full Wikipedia pack the stick used about 40.1 GB of 64 GB, so this fits.

## Why

A beta user who scrolls past the county line and sees a blank map remembers that, and "does it work where I live?" needs an answer at least at town level (`docs/research/2026-11-16-solomon-ideas-council.md`). The cut-down version (no terrain, Latin labels only) was the council's choice: it removes the Terrarium decoder and the glyph work and still covers the first impression. The research estimate was 0.9 GB with terrain to z6; without terrain it is 0.59 GB measured.

Alternatives that lost: z10 (3.8 GB, too much for every stick before buyers ask), terrain z0 to z6 (needs a second elevation decoder), our own Planetiler build of the planet (hours of build time and a planet download for no gain at these zooms).

## Follow-up

- Region add-ons from the same Protomaps build (I5, W4) sit on top of this layer.
- Terrain and non-Latin glyphs, if buyers ask.
