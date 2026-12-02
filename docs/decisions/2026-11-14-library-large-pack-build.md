# Library build for a million-article pack: streaming, no markdown on the stick, separate license list

- Date: 2026-11-14
- Status: accepted (does the follow-ups of `2026-11-05-library-wikipedia-full-pack-deferred.md`)

## Decision

Four changes let `library-build` build and ship the Full Wikipedia pack (971,778 articles, 11.7 GB of markdown):

1. **Streaming build.** `build_library` loads packs with `load_pack_lean`: every article is parsed and checked as before, but only its front matter and picture markers stay in memory. While indexing, each article's file is read again, chunked, inserted, and dropped. `load_pack` (whole bodies) is kept for `library-build check` and tests. Peak memory for Essentials + MedlinePlus + Full is in `docs/library-sources.md`.
2. **No article markdown on the stick.** The app reads passages from the index only. `library-build build --no-article-copies` leaves the `*.md` copies out of `<out>/packs/<pack>-<date>/` (pack.toml, `originals/`, and `images/` are still copied), and `make-stick.sh` never copies them: it copies a prebuilt library without `packs/*/*.md`, and rebuilds with `--no-article-copies`. The dev library (`dev-stick/library`) keeps the copies, since `make-stick.sh` rebuilds a stick's index from them when its packs differ. This applies to every pack, so an Essentials stick also saves about 640 MB.
3. **Separate license list for large packs.** `LICENSES.md` is read whole by `GET /api/about`. A pack with more than 100,000 articles (`LICENSE_LIST_INLINE_MAX`) gets its per-article table in `library/LICENSES-<pack>.md`; `LICENSES.md` keeps the notices and says where the list is. A rebuild removes lists of packs that are no longer large or present. `make-stick.sh` fails if a list that `LICENSES.md` names is missing.
4. **Parallel ZIM reading.** A ZIM over 2 GiB is read by up to 6 `zim_dump.py` processes, each over its own range of entries; one process read about 57 articles a second and was the bottleneck. With 6 the Full fetch ran at about 630 articles a second. `fetch --skip-urls-in <pack>` skips articles whose source URL is already in another pack (the Full pack skips Essentials' WikiMed articles).

## Why

The 2026-11-05 record named the first two as blockers: holding about 12 GB of bodies in memory, and storing all text twice on the stick (markdown copies plus index), with a million small files in one exFAT folder. Dropping the copies only on the stick keeps the dev library able to rebuild any stick's index. A 300 MB `LICENSES.md` would make the About page download it whole on every open; a separate file keeps the attribution on the stick without that cost, and every article's credit line is also stored in the index and shown with each citation.

Alternatives that lost: keeping markdown for small packs only (two layouts for no benefit, since nothing reads them); dropping the per-article list for Wikipedia (CC BY-SA attribution is met by the per-article credit in the app, but a complete list on the stick is the safer reading); one ZIM reader process (a 16 GB ZIM took about 5 hours instead of 26 minutes).

Article order with several readers depends on timing, so the rare duplicate slug (`-2` suffix) can land on a different article between builds. Ids are otherwise stable.
