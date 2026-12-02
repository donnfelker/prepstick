# Split the library index into one file per pack

- Date: 2026-11-15
- Status: accepted (Donn, 2026-11-15); the files are opened on separate connections instead of with `ATTACH`: `2026-11-15-library-index-connections.md`

## Decision

The library index becomes one SQLite file per pack, `library/index/<pack>.sqlite` (FTS5 passages and article metadata), opened together with SQLite `ATTACH` and searched as one library. The int8 vectors are split the same way (`library/index/<pack>.vectors.bin`). `tools/library-build` builds one pack at a time. This lands before the first sticks ship.

## Why

Today `library/index/library.sqlite` is one file: 22.87 GB with Full Wikipedia. Under the update design (`docs/plans/2026-11-15-stick-updater.md`) a change to any pack would replace the whole file, making every library fix a 23 GB update that also needs 23 GB of free space on the stick. Per-pack files make Full Wikipedia its own add-on, keep the full update file at a few GB, and let `make-stick.sh` include or leave out packs without rebuilding the index. Doing it after launch would itself be a 23 GB update for every stick.

Alternative that lost: keep one file and ship binary diffs of it. SQLite pages move on rebuild, so diffs would be large, and diff tooling adds a format the launcher must apply safely forever.

## Follow-up

- Ranking across packs: BM25 scores from separate FTS5 tables must stay comparable; keep the existing Full Wikipedia down-ranking and check the retrieval benchmark (`eval retrieval`) before and after.
- SQLite's default limit is 10 attached databases; raise `SQLITE_MAX_ATTACHED` in the bundled build or cap the pack count.
- User documents keep their own index as today.
