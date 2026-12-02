# North America map pre-installed on every sold stick, with Greenland

- Date: 2026-12-02
- Status: accepted

## Decision

Donn's decisions of 2026-12-02 (2:07 PM America/New_York, recorded on bead ps-te1):

- **Greenland is in.** The North America pack is the 11-box cut in `docs/decisions/2026-12-02-north-america-maps-size.md`: Greenland as two boxes north and south of 67°N, so Iceland is left out. The built archive is `basemap-north-america.pmtiles`, 8,996,928,600 bytes, SHA-256 `34063b24da1733c10d1565f406e62d8bb3b6073df782a503dde423b632b2edfb`, Protomaps build `20261201`, max zoom 13.
- **Every sold stick comes with it.** The North America pack (basemap, gazetteer, `region-north-america.json`, about 9.3 GB) is copied onto every stick that is sold, next to the world overview and the Buncombe County topo pack.
- **It stays an optional update component.** In update files it is the add-on `map-north-america` (`docs/decisions/2026-11-16-update-file-components.md`), not part of the full file. Digital-edition buyers download it, and an app update does not send its 9 GB again.

## Why

- It is what was asked for: maps of all of North America to zoom 13 on the stick, next to the full load. Measured, the 64 GB stick then has about 19.0 GB free.
- Greenland costs 188 MB at zoom 13 on its own, and the 2026-11-16 region catalog already counted it as North America.
- Keeping it out of the full file keeps the full file and its `min_stick_bytes` about 9.3 GB smaller, the same way Full Wikipedia is an add-on in update files and still on the sold stick.

Alternatives that lost: leaving Greenland out (saves about 0.1 to 0.2 GB), making the pack a required component (`make-update --required map-north-america`, so every update and every digital-edition install carries 9.3 GB more), and download only.
