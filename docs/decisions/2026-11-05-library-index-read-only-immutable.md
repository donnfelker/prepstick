# Open the bundled index read-only and immutable

- Date: 2026-11-05
- Status: accepted

## Decision

The bundled `library/index/library.sqlite` is opened with `SQLITE_OPEN_READ_ONLY` through a `file:...?mode=ro&immutable=1` URI, falling back to a plain read-only open if the URI fails. The builder writes it with `journal_mode=DELETE` after `VACUUM`, so it is one self-contained file. A missing index means zero packs, not an error. A present index with a different schema version is an error.

## Why

With `immutable=1` SQLite takes no locks and creates no `-wal` or `-shm` files, which matters on exFAT and on write-protected or slow sticks. The index never changes while the app runs (pack updates happen with the app closed), so immutability is safe.
