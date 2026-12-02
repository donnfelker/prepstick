# GeoNames cities500 for world place search

- Date: 2026-11-16
- Status: accepted

## Decision

World place search uses GeoNames `cities500.txt` (every populated place with 500 or more people), CC BY 4.0, with `admin1CodesASCII.txt` and `countryInfo.txt` for region and country names. `map-build world` writes it to `maps/gazetteer-world.sqlite` in the existing gazetteer format plus a nullable `area` column (older gazetteer files without it still open).

- Kinds: `PPLC` and places of 100,000 or more are `city` (also `PPLA` with 20,000 or more); 10,000 or more, or `PPLA`/`PPLA2`, is `town`; `PPLX` is `suburb`; the rest `village`. Historical, destroyed and abandoned places (`PPLH`, `PPLQ`, `PPLW`, `PPLCH`) are left out.
- Importance: the kind's importance plus 10 per power of ten people, so Paris, France ranks above Paris, Texas.
- Names: the GeoNames name, or its ASCII name when the name is not in Latin script. The area words are indexed, so "paris texas" works.
- Download of 2026-11-17 (UTC): `cities500.zip` SHA-256 `40754836f9b58f2702e53e8d4c531aac2bc04a39d92d798a09afd3456ae661ca`, 237,105 places kept, 71 skipped. Recorded under `sources.geonames` in `region-world.json`.
- Credit in `ATTRIBUTION.md` and the map corner ("GeoNames (CC BY 4.0)"), with a note of what we changed, as CC BY 4.0 asks.

## Why

The world tiles only carry the larger towns as labels and cannot be searched on the server. GeoNames is the standard open list of the world's towns, small (14 MB zip, 27 MB as FTS5), has population for ranking, and its license only asks for credit.

Alternatives that lost: place names pulled from the tiles (not searchable server-side, and only a few per tile at z8), `cities1000` or `cities15000` (fewer small towns, saves little), `allCountries` (1.6 GB, mostly features we do not need), OSM place nodes from the planet (a planet download for the same data).

## Follow-up

- English exonyms from GeoNames alternate names (for example names that GeoNames gives only in the local form) if users miss them.
