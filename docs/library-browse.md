# Library browse and search

Prep Stick may be used in an emergency with no internet. People must find stored material fast, with or without a chat model and without guessing search words. The Library page is built for that: one search box, quick topics, and a browse index of everything on the stick.

## How the UI is organized

| Route | What it shows |
|---|---|
| `#/library` | Search box (searches as you type), Quick topics, then "Browse everything": each pack with its categories as large tiles, an "All A to Z" tile per pack, and "My documents". |
| `#/library?q=<query>` | Search results, grouped by article: title, pack or "My documents", category, number of matching parts, and the snippet with the query words marked. |
| `#/library/browse?pack=<id>` | One pack: its categories as tiles with counts, plus "All A to Z". A pack whose articles have no categories goes straight to the A to Z list. |
| `#/library/browse?pack=<id>&category=<name>&letter=<L>` | A to Z list: letter bar (letters with no titles are disabled), "Find a title" prefix box, and the list itself. `all=1` lists the whole pack. |
| `#/library/browse?pack=documents` | The user's own files, A to Z. |
| `#/library/<id>?p=<passage>` | The reader. |

One click to the library from everywhere: "Library" in the header nav, a "Search or browse the library" button on the chat start screen, and on library-only computers the home screen is the Library page itself (with a short note on why chat is off).

Search box keys: typing searches after 160 ms; Enter opens the first result; Down arrow moves into the results and Up and Down move between them; Escape clears. The query stays in the address (replaced, not pushed, while typing), so Back from the reader returns to the same results.

Browse lists load 200 rows at a time and load more on their own as the end of the list comes near (there is also a "Load more" button). Rows use `content-visibility: auto`, so a list with thousands of rows stays smooth. Each list and each search is cached for the session, and the scroll position is remembered per address, so Back returns to the same rows at the same place.

Quick topics live in `ui/src/lib/quickTopics.ts`. Each one opens the first matching browse category on the stick, or runs a library search. Labels name a topic only; they make no medical claim.

Reader (`ui/src/pages/ReaderPage.svelte`): breadcrumb back to the pack and category list, Back, previous and next part with "Part n of m", text size (A− / A+, 16 to 32 px, default 18 px, remembered in the browser), Find (Ctrl or Cmd+F opens it; Enter and Shift+Enter step through matches; Escape closes), a table of contents from the article's headings (a side column at 1100 px and wider), source URL, license, and credit, and Print. The print view hides the app chrome and the tools and ends with the source and license line.

User documents: listed under "My documents" A to Z, opened in the same reader, and searched with the library (`origin: "documents"`, labeled "My documents"). The Documents page clears the cached browse data after an upload or a delete.

## Server

Endpoints are in `docs/api.md` ("Library browse"). They go through the `LibraryBackend` trait (`crates/server/src/browse.rs`, `library_backend.rs`), which forwards to `prepstick_library::Library::{categories, list_articles, letter_counts}`. The server adds `category` to search hits and `category` and `origin` to articles so the UI can show where each result sits.

## Measured times

Apple M3 Max, release build, loopback HTTP with keep-alive, 25 runs per request after one warm-up. Times are client-side round trips, so server time is a little lower.

Synthetic index built with `library-build` from 50,000 generated articles (150,000 passages, 40 categories, 270 MB) plus the seed pack:

| Request | median ms | p95 ms | max ms |
|---|---|---|---|
| browse index | 0.5 | 0.7 | 1.0 |
| letters, pack | 0.5 | 0.6 | 0.6 |
| letters, category | 0.3 | 0.5 | 2.1 |
| list, pack first page (100) | 0.7 | 1.4 | 1.4 |
| list, pack page of 500 | 3.3 | 3.9 | 4.1 |
| list, pack offset 40,000 | 2.9 | 3.3 | 3.5 |
| list, category + letter | 0.4 | 0.4 | 0.5 |
| list, category offset 1,000 | 0.8 | 0.9 | 1.0 |
| list, title prefix | 0.6 | 0.7 | 0.7 |
| list, all packs | 6.8 | 7.5 | 10.8 |
| list, documents | 0.2 | 0.2 | 0.3 |
| search "water" (50 hits) | 38.4 | 54.2 | 57.2 |
| search "first aid bleeding" | 63.0 | 82.7 | 87.4 |
| search "carbon monoxide generator" | 42.0 | 53.4 | 54.3 |
| search, rare word | 0.3 | 0.4 | 0.4 |
| search "wate" (prefix while typing) | 32.2 | 40.0 | 46.7 |
| article read | 0.2 | 0.2 | 0.3 |

The synthetic text puts 20 common emergency words in about 5% of all word slots, so common-word searches match a large share of the 150,000 passages. That is harsher than real text. Every request is under the 100 ms target.

UI, same index, headless Chrome at 1366x768: scrolling the "All A to Z" list loaded 8,200 rows in about 9 s of continuous scrolling (41 pages); jumping through the list then gave a median frame of 18 ms and a p95 of 29 ms.

The real `dev-stick/library` index had 6 seed articles in 5 categories at the time of measuring: every browse request took 0.2 ms or less (p95) and every search 0.6 ms or less. Measure again when the Essentials pack lands: `python3 scripts/library-browse-timing.py "<launcher URL with token>"`.

## Known issues (library crate)

- Documents rank last in search. With only a few user documents, FTS5 BM25 gives their terms an IDF near zero (FTS5 clamps it to 1e-6), so a matching document scores about 1e-6 against about 10 for library passages and the 1.25 document weight cannot help. Documents still appear, after every library hit, and drop out when 50 library passages match. Needs per-database score normalization in `Library::search_with`.
- PDF text keeps typographic ligatures ("ﬁ", U+FB01), so a PDF that says "zebrafinch" is not found by searching "zebrafinch". Needs Unicode compatibility normalization (NFKC, or at least the ligature range) in `extract.rs` before indexing.
