# Chat database fixtures

One `app-schema-<n>.sqlite` per schema version of `data/app.sqlite` (`MIGRATIONS` in `crates/server/src/db.rs`), as a release with that schema left it: one chat with two messages and, from schema 4, one note.

`fixture_databases_from_every_schema_migrate` opens a copy of each with today's code and checks the data survived the migration to the newest schema. An update file can bring a stick from any earlier version (`docs/plans/2026-11-15-stick-updater.md`, "User data across many versions"), so every schema a release shipped stays here.

After adding a migration, write the new fixture and commit it:

```
cargo test -p prepstick-server -- --ignored write_fixture_databases
```

The writer only adds missing files; it never rewrites an existing fixture. Never edit or remove one.
