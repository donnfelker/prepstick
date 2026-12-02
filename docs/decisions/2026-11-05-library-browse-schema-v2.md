# Library browse: schema v2 with category and letter columns

- Date: 2026-11-05
- Status: accepted

## Decision

Schema version 2 adds `articles.category` (NOT NULL, default "Other") and `articles.letter` (`A` to `Z`, or `#`), three browse indexes (`(pack, category, letter, title COLLATE NOCASE)`, `(pack, letter, title COLLATE NOCASE)`, `(pack, title COLLATE NOCASE)`), and a `browse_counts(pack, category, letter, n)` table that the builder fills once. `category` comes from the `category:` front matter key. `letter` is computed from the title at insert time, with common Latin accents folded (so "Émile" is under E).

Browse order is letter first (`#`, then `A` to `Z`), then title case-insensitive. A title prefix also fixes the letter. That order matches the index, so every browse page is an index range read with no sort, and totals and per-letter counts come from `browse_counts` instead of a count over the pack.

`Library` API: `categories(pack)`, `letter_counts(pack, category)`, `list_articles(&ArticleQuery)` returning `ArticlePage { total, articles }`, and `ArticleInfo.category`. `pack = None` means every bundled pack; `pack = Some("documents")` browses the user's documents, which are all in "Other". Library browse does not mix in documents. `limit` 0 means 100 and is capped at 500.

A version 1 bundled index still opens: it is read-only and immutable, so it cannot be migrated, and browse treats every article as "Other" and sorts in memory. A version 1 documents index is migrated in place (add columns, fill `letter`, add indexes).

## Why

People must find material with no internet and no idea what to search for. Sorting by plain `title COLLATE NOCASE` with a letter filter would need either more indexes or a sort over a whole category, which is slow on a 900k article Full pack read from a USB stick. Precomputed counts keep the browse landing page instant.

## Follow-up

Rebuild every shipped index with this builder so it carries the v2 columns.
