# Server browse endpoints use server-owned types; search hits and articles carry a category

- Date: 2026-11-05
- Status: accepted

## Decision

- `GET /api/library/browse`, `/browse/articles`, and `/browse/letters` go through four new `LibraryBackend` methods (`categories`, `list_articles`, `letter_counts`, `article_category`). The request and response types (`BrowseQuery`, `BrowseCategory`, `BrowseArticle`, `BrowsePage`) live in `crates/server/src/browse.rs`; `RealLibrary` converts from the library crate's `ArticleQuery`, `CategoryInfo`, and `ArticleInfo`.
- The new trait methods have default bodies (empty results; `pack=documents` built from `list_documents`), so other fakes and backends keep compiling.
- The server validates `letter` (one character A to Z, any case, or `#`) and returns `400 bad_request` otherwise; `limit` is clamped to 1 to 500 (default 100).
- `GET /api/library/search` adds `category` to each hit, and `GET /api/library/articles/{id}` adds `category` and `origin`, looked up with one indexed `article_info` call per distinct article.
- Categories in `/browse` are sorted by name with "Other" last.

## Why

Server-owned types keep the HTTP shape fixed if library structs change, and let test fakes implement browse without the library crate. The UI needs the category on hits and articles to label results and build the reader's breadcrumb; adding fields is backward compatible. The extra lookups cost well under a millisecond (see `docs/library-browse.md`).
