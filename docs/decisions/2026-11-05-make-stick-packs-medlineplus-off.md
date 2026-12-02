# make-stick leaves MedlinePlus off by default and rebuilds the index without it

- Date: 2026-11-05
- Status: accepted

## Decision

`scripts/make-stick.sh` keeps a list of packs left off a stick by default (`DEFAULT_EXCLUDED_PACKS`, today `medlineplus`). `--include-pack ID` keeps one. The script reads the pack folders under `<library>/packs/` and the packs the prebuilt index holds. If they match the kept set, it copies the library as before. If not, it runs `library-build build --out <stick>/library <kept pack folders>` (the built pack folders are valid pack inputs), so the index, `packs/`, and `LICENSES.md` on the stick hold only the kept packs. It logs every pack as included or left out and fails if `--include-pack` names a pack that is not there.

## Why

The MedlinePlus pack is pending legal review and was not in the safety eval (`2026-11-05-library-medlineplus-separate-pack.md`), but `dev-stick/library` holds it, so make-stick shipped it by default. The index is what search uses, so dropping only the pack folder would leave MedlinePlus text searchable. Options considered:

- Keep a second, Essentials-only prebuilt index next to the full one: two 900 MB files to keep in step.
- Delete MedlinePlus rows from a copy of the index: needs FTS5 delete commands with the old text for 1,300 articles, and `browse_counts` and `packs` fixed by hand; easy to get subtly wrong.
- Rebuild from the kept pack folders: one code path that `library-build` already tests, about 40 s for Essentials. Chosen.

## Follow-up

- When legal review clears MedlinePlus and an eval round includes it, remove it from `DEFAULT_EXCLUDED_PACKS` with a new record.
