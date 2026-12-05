# The zoom 13 North America pack replaces the zoom 15 North America add-on

- Date: 2026-12-02
- Status: accepted

## Decision

Donn accepted this on 2026-12-04 (9:32 PM America/New_York, recorded on bead ps-te1): there is no zoom 15 North America add-on for now. It can be offered later if a buyer asks.

The catalog region `north-america` (`tools/map-build/regions.json`) becomes the zoom 13 pack that ships on every stick (`docs/decisions/2026-12-02-north-america-map-on-every-stick.md`), using the catalog's per-region `max_zoom`. There is no zoom 15 North America add-on any more. Street-level zoom 15 detail in North America stays available for each US state as its own add-on (`us-<postal code>`, with directions); Canada, Mexico, Central America, the Caribbean, and Greenland have zoom 13 only.

Measured with `pmtiles extract --dry-run` on build `20261201` (`extract-region --measure`, 2026-12-02), basemap only, without place lists and road graphs:

| Add-ons | Count | Basemaps together |
|---|---:|---:|
| World regions at zoom 15 | 14 | 138.2 GB |
| North America at zoom 13 | 1 | 9.0 GB |
| US states at zoom 15 | 50 | 26.2 GB |
| All | 65 | 173.4 GB |

The zoom 15 North America add-on it replaces was 36 GB (the 2026-11-16 boxes, measured on `20261115`).

## Why

- One id per area: `map-north-america` is the component the stick already holds. A second, zoom 15 North America add-on would put a 36 GB file over the same area as the pre-installed 9 GB one, and it does not fit on a 64 GB stick next to the full load (it needs about 72 GB).
- Where zoom 15 matters most for directions, the US states, it stays, one state at a time.

Alternative: keep a separate add-on, for example `north-america-z15` (about 36 GB at zoom 15 with the 11 boxes), for buyers whose drive has the room. The catalog and `extract-region` already support it with one more entry. It is left out until a buyer asks.
