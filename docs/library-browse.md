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

Quick topics live in `ui/src/lib/quickTopics.json` (`library-build fallback` reads the same file). Each one opens the first matching browse category on the stick, or runs a library search. Labels name a topic only; they make no medical claim.

Reader (`ui/src/pages/ReaderPage.svelte`): breadcrumb back to the pack and category list, Back, previous and next part with "Part n of m", text size (A− / A+, 16 to 32 px, default 18 px, remembered in the browser), Find (Ctrl or Cmd+F opens it; Enter and Shift+Enter step through matches; Escape closes), a table of contents from the article's headings (a side column at 1100 px and wider), source URL, license, and credit, and Print. Articles made from a PDF on the stick show "View original page" (the toolbar opens the page of the part in view, and a "Page N" link starts each part on a new page); it opens the PDF in a new tab at that page. Pictures kept from Ready.gov, CDC, and EPA pages show inline, between the paragraphs they sat between, with their alt text. Chat sources from a PDF article have the same "View original page" link (`docs/api.md` "Library originals"). The print view hides the app chrome and the tools and ends with the source and license line.

User documents: listed under "My documents" A to Z, opened in the same reader, and searched with the library (`origin: "documents"`, labeled "My documents"). The Documents page clears the cached browse data after an upload or a delete.

## Server

Endpoints are in `docs/api.md` ("Library browse"). They go through the `LibraryBackend` trait (`crates/server/src/browse.rs`, `library_backend.rs`), which forwards to `prepstick_library::Library::{categories, list_articles, letter_counts}`. The server adds `category` to search hits and `category` and `origin` to articles so the UI can show where each result sits.

## Measured times

Apple M3 Max, release build, loopback HTTP with keep-alive, 25 runs per request after one warm-up (`python3 scripts/library-browse-timing.py "<launcher URL with token>"`). Times are client-side round trips, so server time is a little lower.

**Essentials pack (2026-11-06):** the stick image `scripts/make-stick.sh` builds (Essentials only: 65,799 articles, 474,498 passages, 69 categories, 900 MB index), launcher with no chat model.

| Request | median ms | p95 ms | max ms |
|---|---|---|---|
| browse index | 0.3 | 0.3 | 0.4 |
| letters, pack | 0.3 | 0.3 | 0.3 |
| letters, category | 0.2 | 0.2 | 0.2 |
| list, pack first page (100) | 0.5 | 0.5 | 0.6 |
| list, pack page of 500 | 2.0 | 3.3 | 105.1 |
| list, pack offset 40,000 | 1.5 | 1.6 | 1.7 |
| list, category + letter | 0.2 | 0.2 | 0.2 |
| list, category offset 1,000 | 0.2 | 0.2 | 0.2 |
| list, title prefix | 0.7 | 0.8 | 0.8 |
| list, all packs | 7.7 | 7.9 | 8.0 |
| list, documents | 0.2 | 0.2 | 0.2 |
| search "water" (50 hits) | 64.8 | 65.5 | 66.6 |
| search "first aid bleeding" | 65.5 | 66.5 | 67.7 |
| search "carbon monoxide generator" | 75.9 | 77.1 | 78.2 |
| search, rare word | 0.2 | 0.3 | 0.3 |
| search "w" (one letter while typing) | 27.3 | 27.7 | 28.2 |
| search "wat" (prefix while typing) | 1.0 | 1.2 | 1.3 |
| search "wate" (prefix while typing) | 61.8 | 63.1 | 63.9 |
| article read | 0.2 | 0.2 | 0.2 |

Every median and p95 is under the 100 ms target. One run of the 500-row page took 105 ms (the other 24 were 3.3 ms or less); browse lists load 200 rows at a time, so the UI does not hit that request. Searches for common words take 60 to 80 ms, the slowest part.

Earlier, on a synthetic 50,000-article index (150,000 passages, 270 MB) with 20 common emergency words in about 5% of word slots, every request was also under 100 ms (common-word searches 32 to 63 ms median). UI on that index, headless Chrome at 1366x768: scrolling "All A to Z" loaded 8,200 rows in about 9 s of continuous scrolling (41 pages); jumping through the list then gave a median frame of 18 ms and a p95 of 29 ms.

## Fixed issues (library crate)

Both issues listed here earlier are fixed (`docs/decisions/2026-11-05-library-search-merge-and-nfkc.md`): user documents no longer rank last (scores are normalized per database before the merge), and text is NFKC-normalized before indexing, so a PDF ligature like "ﬁ" matches a plain "fi" search.
