# Gazetteer: SQLite FTS5 with kind words

- Date: 2026-11-05
- Status: accepted

## Decision

`gazetteer-<region>.sqlite` has `places(id, name, kind, lat, lon, importance)` and a contentless FTS5 table over `name` and `kind_words` (for example "hospital medical emergency room er", "fuel gas station petrol"), tokenizer `unicode61 remove_diacritics 2`. It is built from OSM points and area centroids (settlements, peaks, named water bodies, and the POI kinds) plus FEMA shelter sites. Unnamed water sources, shelters, and similar POIs get a generic name ("Spring", "Drinking water") so kind searches find them. Queries become quoted prefix terms joined with AND, then OR when AND finds nothing; nothing else reaches FTS5. Results rank by exact name, then name prefix, then importance (city over town over hospital and so on), then BM25, and duplicates within about 500 m with the same name and kind are dropped. The file opens read-only with `immutable=1`, like the library index.

## Why

Kind words let "nearest hospital" and "gas station" work without a separate category search. AND first keeps "Black Mountain" from matching every mountain. The quoting approach matches the library's safe query builder.
