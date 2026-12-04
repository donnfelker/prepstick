# North America map pack: licensing and attribution

- Date: 2026-12-02
- Status: accepted 2026-12-02. Licensing verdict for Donn on bead ps-te1 (19:17 UTC): ship on this reading. Of the "Open calls for Donn", call 4 is decided (Decision, point 5); calls 1 to 3 are pre-launch steps, not ship blocks. The notices are on branch `maps/north-america`: `bcd6bec` (ODbL text, About page), `c830182` (credit text), `e94b21b` (how the files were made).

**Not legal advice.** This record reads the license texts and the publishers' own pages, quoted below with their addresses, as of 2026-12-02. A lawyer should review it before sticks with this pack are sold (`docs/needs-donn.md`, section 7).

## What the pack holds

The North America pack is a region add-on (`docs/decisions/2026-11-16-region-addons.md`), update component `map-north-america`, built by `map-build extract-region north-america`:

- `basemap-north-america.pmtiles`: `pmtiles extract` of Protomaps daily build 20261201 (schema 4.15.2) to zoom 13. The build choice is the lead's record, `docs/decisions/2026-12-02-protomaps-build-20261201.md`.
- `gazetteer-north-america.sqlite`: GeoNames `allCountries` cut to the region's boxes. It holds OpenStreetMap safety places (hospitals, pharmacies, shelters) only if it is built with an OSM extract.
- `region-north-america.json`: sources, hashes, the map corner `attribution` list, and `credits_md`.
- No road graph.

What is inside the tiles, from the Protomaps layer docs (https://docs.protomaps.com/basemaps/layers) and its data license list (https://github.com/protomaps/basemaps/blob/main/LICENSE_DATA.md):

| Data in the tiles | Source | License |
|---|---|---|
| Roads, places, POIs, buildings, land use, water | OpenStreetMap | ODbL 1.0 |
| Land and ocean outlines from zoom 6 | OSMCoastline polygons from osmdata.openstreetmap.de | ODbL 1.0 ("which is also ODbL licensed") |
| Land, lakes and ocean to zoom 5, some place points, the `brk_a3` border field | Natural Earth | public domain |
| Land cover, zoom 0 to 7 | Daylight landcover theme, made from ESA WorldCover 2020 | CC BY 4.0 ("derived from the ESA WorldCover dataset, available under CC-BY 4.0") |
| POI ranking only (which zoom a POI appears at) | QRank | CC0 1.0 (https://github.com/brawer/wikidata-qrank, "dedicated to the Public domain via CC0-1.0") |

LICENSE_DATA.md also mentions Overture and the tangrams icons. The layer docs list neither as an input to the tiles, and Prep Stick draws POIs as circles without the icon set, so neither is credited.

## What each license asks of a sold, offline stick

### OpenStreetMap: Open Database License 1.0

Text: https://opendatacommons.org/licenses/odbl/1-0/ (the copy shipped on the stick is the SPDX text, see "Decision").

- **Selling is allowed.** Section 3.1: "These rights explicitly include commercial use, and do not exclude any field of endeavour." OSMF FAQ (https://osmfoundation.org/wiki/Licence/Licence_and_Legal_FAQ): "You can charge any amount of money you want for any service or data you provide."
- **Produced Work notice** (section 4.3): "if you Publicly Use a Produced Work, You must include a notice associated with the Produced Work reasonably calculated to make any Person that uses, views, accesses, interacts with, or is otherwise exposed to the Produced Work aware that Content was obtained from the Database ... and that it is available under this License." Selling sticks is public use; the FAQ treats onward distribution to third parties as such.
- **How to attribute** (OSMF Attribution Guidelines, adopted by the OSMF board 2021-06-25, https://osmfoundation.org/wiki/Licence/Attribution_Guidelines): "The historical forms of attribution “© OpenStreetMap contributors” or “© OpenStreetMap” are acceptable." "Attribution must also make it clear that the data is available under the Open Database License." For interactive maps "the credit should typically appear in a corner of the map", and "There needs to be a way to access more information, including origin and licence of the data", for example "an ‘About’ option in a menu". The guidelines say nothing specific about offline apps or USB media.
- **Derived databases** (sections 4.2, 4.4, 4.6). A derived database that is publicly used must be offered under the ODbL (4.4.a), with "a copy of this License ... or its Uniform Resource Identifier (URI)" in the database and in any relevant documentation (4.2.b), or where users would look for it when a file's structure cannot hold a notice (4.2.d). 4.6: "If You Publicly Use a Derivative Database or a Produced Work from a Derivative Database, You must also offer to recipients ... a copy in a machine readable form of: a. The entire Derivative Database; or b. A file containing all of the alterations made to the Database or the method of making the alterations to the Database (such as an algorithm)", "at no more than a reasonable production cost for physical distributions". In the add-ons, the OSM safety places in a gazetteer and the road graphs are derived databases (`credits_md` already calls them that). The North America pack has no road graph, and has OSM safety places only if built with an extract.
- **Are the tiles a Produced Work or a database?** Protomaps distributes the tiles "as an Open Database License Produced Work (OpenStreetMap attribution required)" (https://docs.protomaps.com/basemaps/downloads). The OSMF Produced Work guideline (endorsed 2014-06-06, https://osmfoundation.org/wiki/Licence/Community_Guidelines/Produced_Work_-_Guideline) gives the test: "If the published result of your project is intended for the extraction of the original data, then it is a database ... Otherwise it is a Produced Work." Its Examples section says "None." The FAQ says a tile service "would be deemed a Produced Work" only as "likely". Vector tiles carry names, tags and geometry, so the question is not settled for a whole continent shipped as one file. The record treats them as a Produced Work, as Protomaps does, and leaves the other reading to the lawyer (open call 3).
- **No locks** (section 4.7): no "terms or any technological measures" that restrict ODbL rights, unless an unrestricted copy is also given without extra fee (4.7.b). The map files on a stick are plain files. The passphrase lock seals user data only (chats, notes, photos, pins). But update files, including the add-on `map-north-america`, are encrypted for transport (`docs/update-file-format.md`, XChaCha20-Poly1305) and decrypted onto the stick by the launcher. Whether that counts under 4.7 is open call 3.
- **Name**: the OSMF Trademark Policy (adopted 2018-01-07, https://osmfoundation.org/wiki/Trademark_Policy) allows factual use such as "This company's maps are based on OpenStreetMap", but not "OpenStreetMap" or "OSM" in a product name, a domain, or the logo in marketing without a trademark licence, and nothing that suggests endorsement.

### Protomaps basemap

- License of the tiles: ODbL Produced Work, attribute OpenStreetMap (downloads page above; README https://github.com/protomaps/basemaps: "Tilesets are ODbL, attribute OSM"; "All code is BSD-3"; "Map design is CC0").
- Crediting Protomaps is asked for, not required: "We kindly request that you attribute the Protomaps project ... but you are not required to do so." Prep Stick credits it in the corner and in `ATTRIBUTION.md`.
- Naming: "If you distribute a modified 'fork' of these basemap styles or tilesets ... you must name your product or service something different from Protomaps." The product is Prep Stick, and the credits name "the Protomaps basemap, daily build N" only as the source.
- No fee for downloads. The fee applies to the hosted Tile API: "The Protomaps Tile API is free for non-commercial use. For commercial use, become a GitHub Sponsor." (https://protomaps.com/api). Prep Stick does not use the API; it cuts the daily build once at build time.
- Site terms (https://protomaps.com/legal) apply to "the Protomaps website ..., online services, mobile and other applications" (the "Site"), and say nothing about downloaded builds. Among their rules: you must not "use the Site for "Real Time Navigation"", which covers turn-by-turn navigation of any vehicle and maps on a moving vehicle, and you must not "harvest" or "scrape" the Site "on a mass basis" without written permission. Prep Stick has turn-by-turn directions, from its own OSM road graphs (not Protomaps data), drawn over Protomaps tiles in the US state and New Zealand add-ons. It has no GPS. The North America pack has no road graph. Whether these site rules reach a downloaded build is open call 1. Licensing questions go to support@protomaps.com (README and legal page).
- Builds are short-lived: "All builds for the past week" and "The latest build for each patch version" are kept. Build 20261115 (the world overview's pin) returned HTTP 404 on 2026-12-02. This is not a license term, but it means the SHA-256 in `region-<id>.json` is the only record of what shipped, so the cut is kept.

### GeoNames: CC BY 4.0

- License: "This work is licensed under a Creative Commons Attribution 4.0 License" (https://download.geonames.org/export/dump/readme.txt). "commercial usage is allowed" and "You should give credit to GeoNames when using data or web services with a link or another reference to GeoNames." (https://www.geonames.org/export/).
- CC BY 4.0 section 3(a)(1) (https://creativecommons.org/licenses/by/4.0/legalcode.en): keep the creator's name, "a notice that refers to this Public License", "a notice that refers to the disclaimer of warranties", and "a URI or hyperlink to the Licensed Material to the extent reasonably practicable" when the licensor supplies them; "indicate if You modified the Licensed Material"; and include "the text of, or the URI or hyperlink to, this Public License". 3(a)(2) allows "any reasonable manner based on the medium". GeoNames supplies a disclaimer: "The Data is provided "as is" without warranty or any representation of accuracy, timeliness or completeness." Before this record, the credits had the name, link, license, and changes, but not the disclaimer.
- No locks: section 2(a)(5)(B), you may not "apply any Effective Technological Measures to" the material if that restricts a recipient's rights. Same question as ODbL 4.7 for encrypted update files (open call 3).
- GeoNames' about page lists one upstream credit, "Contains Ordnance Survey data Crown copyright and database right 2010" (https://www.geonames.org/about.html). That is Great Britain data: not in the North America cut, but possibly in the world list (cities500) and the `uk-ireland` add-on (open call 3).

### Natural Earth: public domain

"All versions of Natural Earth raster + vector map data found on this website are in the public domain." "No permission is needed to use Natural Earth. Crediting the authors is unnecessary." (https://www.naturalearthdata.com/about/terms-of-use/). Prep Stick credits it anyway.

### ESA WorldCover 2020: CC BY 4.0

"provided free of charge, without restriction of use" under CC BY 4.0. Map credit asked for: "© ESA WorldCover project [year] / Contains modified Copernicus Sentinel data ([year]) processed by ESA WorldCover consortium" (https://esa-worldcover.org/en/data-access). Already credited since `docs/decisions/2026-11-16-world-landcover-credit.md`.

## Decision

1. **The North America pack is credited like every region add-on.** Its `credits_md` comes from `credits_md()` in `tools/map-build/src/addon.rs` with `max_zoom` 13: the Protomaps build, OpenStreetMap (ODbL), Natural Earth, ESA WorldCover, and GeoNames (CC BY 4.0, what was changed). Its map corner list is the add-on list: "© OpenStreetMap contributors · Protomaps basemap, build 20261201 · GeoNames (CC BY 4.0) · Natural Earth (public domain) · ESA WorldCover 2020 (CC BY 4.0)". The app adds `credits_md` to `ATTRIBUTION.md` when the file lacks it (`Maps::attribution_md`), so the pack is credited however it arrives. Nothing North America specific is needed.
2. **The credit text names the ODbL itself and keeps GeoNames' disclaimer.** In `credits_md`, the world section and the topo `ATTRIBUTION.md`: the license address https://opendatacommons.org/licenses/odbl/1-0/ next to the OSM copyright page (ODbL 4.2.b), "A derived database, available under the ODbL 1.0" for OSM places and road graphs (4.4), GeoNames' "as is" notice (CC BY 3(a)(1)(A)(iv)), and ESA's credit with the year. These strings are in `tools/map-build/src` (commit `c830182`) and take effect when each pack is rebuilt; packs built before keep their older `credits_md`.
3. **The full ODbL text ships on every stick**: `packaging/licenses/OpenStreetMap-ODbL-1.0.txt` (copied to `licenses/`, part of the `app` update component). It starts with a short note on which map files are Produced Works and which are derived databases, then the license text from the SPDX License List (https://github.com/spdx/license-list-data/blob/main/text/ODbL-1.0.txt; the opendatacommons.org plain text address now returns a web page). CC BY 4.0 allows a link instead of the text, so no CC BY file is added.
4. **The app shows the full map credits.** The About page section "Map sources and licenses" renders `attribution_md` from `GET /api/maps`, replacing the old line "Offline maps are planned for a later version." Before this, `attribution_md` was served but shown nowhere, so the only credit in the app was the map corner line. The header menu's "About and licenses" is the "‘About’ option in a menu" the OSMF guidelines describe.
5. **Each pack says how its files were made (ODbL 4.6).** After the credits, every add-on's `credits_md` ends with "How these files were made": the `map-build` command; the Protomaps planet build it was cut from (address, size, BLAKE3), with `--maxzoom`, the boxes, and the cut's size and SHA-256; the GeoNames file, its SHA-256, and the filter; and, when the pack has them, the steps for the OSM safety places and the road graph. All of it comes from the fields each build records, and a field a build did not record is left out (`method_md` in `tools/map-build/src/addon.rs`). The world overview's section says the same for its cut and its GeoNames list (`world.rs`), and the topo packs' `ATTRIBUTION.md` has a fixed paragraph that points to the source file and box in `region-<id>.json` (`main.rs`). Commit `e94b21b`. The derived files themselves are on the stick. There is no written offer of copies on request; whether one is needed stays with the lawyer (call 3).

## Why

- Every source allows commercial use: ODbL 3.1, CC BY 4.0, GeoNames ("commercial usage is allowed"), Natural Earth (public domain), ESA ("without restriction of use"). What they ask is notice, and for derived databases, share-alike and access. Points 2 to 4 close the gaps found: no license address or text for the ODbL, no GeoNames disclaimer notice, and no screen showing the credits.
- A physical, offline stick cannot rely on links being followed, so the license text goes on the stick, and the credits are in the app, not only in a file.
- Alternatives that lost: a "Map credits" link in the map corner (more UI in a crowded corner; the menu's About page already meets the guideline, and can be added later); a CC BY 4.0 text file (the license allows a link, and the stick already carries several long texts); dropping the land cover layer to avoid the ESA credit (rejected before, `2026-11-16-world-landcover-credit.md`).

## Open calls for Donn

On bead ps-te1.3 as `NEEDS-DONN:` comments, each with options and a recommendation:

1. Ask Protomaps (support@protomaps.com) in writing that a sold offline product with a `pmtiles extract` of a daily build is fine under the ODbL and their attribution request, and that the site's "Real Time Navigation" and "harvest/scrape" rules do not apply to downloaded builds or to Prep Stick's directions.
2. Whether to sponsor Protomaps. Not required for downloads.
3. Lawyer review of: tiles as Produced Work or database; how Prep Stick meets ODbL 4.6 for the derived databases it ships; encrypted update files under ODbL 4.7 and CC BY 4.0 2(a)(5)(B); GeoNames' Ordnance Survey line for British places.
4. How to meet ODbL 4.6 in practice: rely on the derived files being on the stick plus a written method in `ATTRIBUTION.md`, publish the `map-build` source, or offer copies on request at a support address.

Decided 2026-12-02 (verdict on bead ps-te1): call 4 is the written method with the files on the stick (Decision, point 5). Calls 1 to 3 stay open as pre-launch steps, listed in `docs/needs-donn.md` section 7. The Protomaps email is a draft for Donn on bead ps-te1.3; agents do not send it.

## Follow-up

- Done in ps-te1.4 (`8370806`, `e245f7b`): `docs/maps.md` "Credits" names `licenses/OpenStreetMap-ODbL-1.0.txt`, and `docs/needs-donn.md` section 7 lists the calls above.
- Rebuild the sample add-ons (`us-nc`, `new-zealand`) and rerun the world overview's `manifest` step before release, so their credits carry the text in points 2 and 5. The North America pack built on 2026-12-02 already does (its `region-north-america.json` was rewritten after `e94b21b`).
- If the North America pack is built with an OSM extract (safety places), its `credits_md` gets the derived database line by itself.
