# North America map at zoom 13: measured size and the 64 GB stick budget

- Date: 2026-12-02
- Status: accepted

## Decision

The North America map pack is one PMTiles archive, `basemap-north-america.pmtiles`, cut from the Protomaps build `20261201` (`docs/decisions/2026-12-02-protomaps-build-20261201.md`) to max zoom 13, with a GeoNames place list, `gazetteer-north-america.sqlite`. It fits on the 64 GB exFAT stick next to the full load (models, Essentials and Full Wikipedia library), with about 19 GB left over.

North America is these boxes, `[west, south, east, north]`:

| Box | Covers |
|---|---|
| `[-180.0, 24.0, -52.0, 60.0]` | the lower 48 states, southern Canada, Newfoundland, southern Alaska, the Aleutians east of 180°, Bermuda, northern Mexico |
| `[-180.0, 60.0, -61.0, 75.0]` | northern Canada and Alaska |
| `[-180.0, 75.0, -74.0, 84.0]` | the Canadian Arctic islands |
| `[-74.0, 79.5, -60.0, 84.0]` | northeastern Ellesmere Island (Alert) |
| `[-118.5, 14.0, -59.0, 24.0]` | Mexico south of 24°N, the Caribbean, the Bahamas |
| `[-92.5, 7.0, -77.0, 14.0]` | Central America to Panama |
| `[-70.5, 11.9, -68.0, 12.7]` | Aruba, Curaçao, Bonaire |
| `[-62.0, 10.0, -59.0, 14.0]` | Trinidad and Tobago, Grenada, Saint Vincent, Saint Lucia, Barbados |
| `[-160.6, 18.8, -154.7, 22.4]` | Hawaii (the `us-hi` box) |
| `[-73.5, 67.0, -11.0, 84.0]` | Greenland north of 67°N (pending Donn, see Follow-up) |
| `[-61.0, 59.5, -25.0, 67.0]` | Greenland south of 67°N (pending Donn) |

Boxes are rectangles because the app's "detailed region" checks read `boxes`. They take in small slivers outside North America: eastern Chukotka east of 180°, part of Colombia's Chocó, and the Paria and Paraguaná coasts of Venezuela. Greenland is split at 67°N, as in the 2026-11-16 catalog, so Iceland stays out (one Greenland box from 59.5°N to 84°N would hold all of Iceland, 89 MB at zoom 13). The 2026-11-16 catalog box reached 5°N and took in Barranquilla, Cartagena, Caracas, and Maracaibo; these boxes do not.

## Measured sizes

`pmtiles extract https://build.protomaps.com/20261201.pmtiles --region=<MultiPolygon of the boxes> --maxzoom=<z> --dry-run`, pmtiles 1.31.2, 2026-12-02. The dry run reads only the directories and prints sizes to two significant figures.

| Max zoom | Without Greenland (9 boxes) | With Greenland (11 boxes) | Tile entries (11 boxes) |
|---|---:|---:|---:|
| 12 | 4.2 GB | 4.3 GB | 1,510,049 |
| 13 | 8.9 GB | 9.0 GB | 5,022,713 |
| 14 | 18 GB | 18 GB | 16,649,417 |
| 15 | 35 GB | 36 GB | 54,421,081 |

At zoom 13, by part: the first box (lower 48 states, southern Canada, southern Alaska) 6.3 GB; the three boxes north of 60°N 2.1 GB; Mexico south of 24°N, Central America and the Caribbean 447 MB; Hawaii 7.1 MB; the two Greenland boxes alone 188 MB.

Checks of the dry run against real files: the world overview at zoom 8 is 565 MB as a dry run on `20261201` and was 561,362,308 bytes as built from `20261115`; a real cut of North America at zoom 13 with the single Greenland box that included Iceland (bead ps-te1.2) is 9,085,330,114 bytes where the dry run said 9.1 GB. The 11-box archive's exact size and SHA-256 are recorded with the build.

Place search: `gazetteer-north-america.sqlite`, GeoNames `allCountries.zip` of 2026-12-02 (SHA-256 `17a2f5ffbb46976a505ed0b050d84a8bfbc007da41822abb1a96213b8f72447b`) cut to the 11 boxes, with the `places_kind_lat` index (`docs/decisions/2026-12-02-gazetteer-place-index.md`): 273,145,856 bytes, 1,772,513 places, built in 48 s. No OpenStreetMap safety places: a continent's OSM extract is not part of the build, so hospitals and clinics come from GeoNames (15,054 and 207) and the pack says `"safety_pois": false`.

## Stick budget

A 64 GB stick holds about 64.0 billion bytes on exFAT (`docs/library-sources.md`, "Space on a 64 GB stick"). Sizes in GB (10^9 bytes):

| Part | Size |
|---|---:|
| Everything but maps (models 8.42, vision projectors 1.59, speech 0.15, search model 0.04, app and engines about 1.0, library Essentials 1.30, Full Wikipedia 22.61) | 35.11 |
| World overview: basemap 0.561, gazetteer 0.027 | 0.59 |
| Buncombe County topo pack: 0.0335, road graph 0.0073 | 0.04 |
| North America basemap, zoom 13, with Greenland (dry run) | 9.0 |
| North America gazetteer | 0.27 |
| **Total** | **about 45.0** |
| Left for chats, notes, user documents, and add-ons | **about 19.0** |

Without Greenland the basemap is about 0.1 GB smaller. At other zooms, with the same parts: zoom 12 leaves about 23.7 GB free; zoom 14 leaves about 10.0 GB, at the 10 GB floor set for this work; zoom 15 needs about 72 GB and does not fit. On a 128 GB stick (128 billion bytes nominal, not measured on a real stick), zoom 15 fits with about 56 GB free.

One file on exFAT: exFAT has no 4 GB file limit (the 22.9 GB Wikipedia index already ships as one file), and a single 9 GB file wastes at most one cluster.

## Why zoom 13

- It is what was asked for, and it is the Buncombe County topo pack's max zoom (13; the map overzooms past it).
- Zoom 14 doubles the file (18 GB) and leaves about 10 GB, which is too little for a user's documents and a later pack. Zoom 15 (36 GB) does not fit with the Full library.
- Zoom 12 (4.3 GB) would save about 4.7 GB for one zoom level less. What the zoom 13 tiles hold that zoom 12 does not is checked from real tiles under bead ps-te1.4.
- Street-level z15 detail and directions stay available for one state at a time as region add-ons (`docs/decisions/2026-11-16-region-addons.md`), drawn on top of the North America pack.

## Follow-up

- Greenland: in or out is Donn's call (NEEDS-DONN on bead ps-te1). The pack is built with it; without it, the 9-box archive is cut locally from the built file and is about 0.1 to 0.2 GB smaller.
- The basemap number here is a dry run. The built archive's exact size and SHA-256 go in `region-north-america.json` and `docs/maps.md` (bead ps-te1.2), and `docs/library-sources.md` replaces its 5.0 GB maps estimate with the measured total (bead ps-te1.4).
