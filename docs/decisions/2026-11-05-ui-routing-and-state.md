# UI uses a hand-written hash router and Svelte 5 rune stores

- Date: 2026-11-05
- Status: accepted

## Decision

No router or state library. `src/lib/links.ts` parses the hash routes from `docs/api.md`; `src/lib/app.svelte.ts` and `src/lib/chat.svelte.ts` hold state with `$state` classes. Chat sessions outlive their view, so an answer keeps streaming if the user opens the library mid-answer. `#/library?q=<query>` is added so a search survives Back from the reader (an extension of the `#/library` route, no server change).

TypeScript is pinned to 6.x because svelte-check 4 does not support TypeScript 7 yet.

## Why

Six routes do not need a dependency. The whole bundle is about 67 KB gzipped, well under the 300 KB budget for old laptops.
