# Library browse UI: browse-first Library page, paged lists, reader tools

- Date: 2026-11-05
- Status: accepted

## Decision

- The Library page (`#/library`) is browse-first: one search box that searches as you type, a Quick topics row, then every pack with its categories as tiles and "My documents". On library-only computers the home screen is this page.
- Browse lives at `#/library/browse?pack=&category=&letter=&title=&all=1`. The article id `browse` is reserved (library ids are slugs of titles, so a clash needs an article titled exactly "Browse").
- Long lists are paged (200 rows) with automatic "load more" near the end and a button, plus `content-visibility: auto` on rows. No virtual list.
- Lists and searches are cached per address for the session, and scroll positions are remembered per address, so Back returns to the same rows and place. While typing, the search query replaces the address instead of pushing one entry per keystroke.
- Search results are grouped by article (best passage first, with a count of other matching parts) and fetched with limit 50.
- Quick topics are one config file, `ui/src/lib/quickTopics.ts`: each opens a matching browse category if one exists, else runs a search.
- The full reader is `ReaderPage.svelte` with its own fetch; the chat side panel keeps the smaller `ArticleView`. Find wraps matches in `<mark>` elements (works in every browser, unlike the CSS Highlight API). The text size is kept in `localStorage` (per browser), not in `settings.json`, since it is a viewing preference and should not change the settings contract.
- The dev mock has a generated 24,000 article pack so long lists can be tried without the real index.

## Why

Donn asked for a browsable index for emergencies: people must reach stored material in a click or two without knowing what to search for. Paging with automatic loading is simpler than a virtual list, keeps browser find and printing of the list working, and measured smooth at 8,200 loaded rows. A separate `browse` path keeps browse addresses readable and shareable in the hash. Grouping search hits avoids one long article filling the list.

## Follow-up

- Fill in `categories` hints in `quickTopics.ts` once the Essentials pack's category names are final.
- Search ranking of user documents and PDF ligatures are library crate issues; see `docs/library-browse.md`.
