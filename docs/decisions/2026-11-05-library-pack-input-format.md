# Library pack input format

- Date: 2026-11-05
- Status: accepted

## Decision

A pack is a folder with `pack.toml` (or `pack.json`) holding `id`, `name`, `date`, and one markdown file per article with a `---` front matter block: `id`, `title`, `source_url`, `license`, optional `credit`, `pack`, `weight`. `library-build build --out <library dir> <pack dirs...>` writes `index/library.sqlite`, `packs/<pack>-<date>/` (copies of the source files), and `LICENSES.md`. `pack.toml` supports only `key = "value"` lines; there is no TOML crate.

## Why

Markdown with front matter is easy to review in a diff and easy for later fetchers to emit. A full TOML parser is not worth a dependency for three string keys.
