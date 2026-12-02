# Map UI: MapLibre and pmtiles from npm, local style and glyphs

- Date: 2026-11-05
- Status: accepted

## Decision

The map page uses `maplibre-gl` 6.16 and `pmtiles` 4.5 from npm. The page is a lazy chunk (`import('./pages/MapPage.svelte')`), so the start page does not load MapLibre. The style is built in `ui/src/lib/mapstyle.ts` for light and dark themes; it references only `pmtiles://<origin>/maps/...` and `<origin>/glyphs/{fontstack}/{range}.pbf`. Glyphs are Noto Sans Regular, Medium, and Italic, ranges 0-255, 256-511, and 8192-8447 (about 800 KB), from the Protomaps basemaps-assets repo, in `ui/public/glyphs/` with no spaces in folder names. No sprites: POIs are colored circles with labels. Our own corner text shows "© OpenStreetMap contributors · USGS · FEMA" at all widths instead of MapLibre's collapsible control. A unit test runs the MapLibre style validator and checks that every URL in the style is on this server.

Bundle cost: start chunk 213.0 KB to 216.5 KB; map chunk 1,120 KB JS (308 KB gzip) plus 75 KB CSS; MapLibre worker 519 KB; glyphs about 800 KB. About 2.5 MB more in the embedded UI.

## Why

MapLibre needs glyphs for any text, and place names are essential on a map, so a text-free style was not an option. Three ranges cover Latin, Latin Extended-A, and common punctuation for US place names; other characters skip their glyphs (a 404 from our own server, no outbound request). The headless check loaded the map, search, pins, layer toggles, dark theme, and phone width with every request going to 127.0.0.1.

## Follow-up

Add the SIL Open Font License text for Noto Sans to `licenses/` (outside the maps area).
