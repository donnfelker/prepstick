# Add-on pack credits travel in their own file; the book pack is opt-in in release images

- Date: 2026-11-16
- Status: accepted. Supersedes the first bullet of `2026-11-16-merged-launch-addons-in-update-files.md` (the book pack in every release image) and the `LICENSES.md` line of `2026-11-16-addon-files-built-once.md` ("a missing pack would lose its credits"). Adds to `2026-11-16-update-file-components.md`.

## Decision

- **`library/LICENSES.md` credits the `essentials` pack only.** It has the library notices and the essentials articles, as before. Every other pack (`wikipedia-full`, `self-reliance`, any later one) gets its own `library/LICENSES-<pack>.md`: a title, the notices its articles need, its original files and pictures, then its article table. `library-build build` and `library-build licenses` write them (`crates/library/src/build.rs`, `REQUIRED_PACK`). A pack over 100,000 articles says so above its table.
- **Each list travels with its pack.** `make-update` already sorts `library/LICENSES-<id>.md` into the add-on `pack-<id>` (or `wikipedia-full`), so a stick holds the credits of exactly the packs on it. `make-update build` now stops when an add-on pack in the image has no list of its own. `make-stick.sh` writes the lists again when a kept pack has none, or has the older kind that left its notices to `LICENSES.md`, and stops when one is still missing.
- **`/api/about` adds the lists.** `library_licenses_md` is `LICENSES.md` followed by each `library/LICENSES-<pack>.md` whose pack index (`library/index/<pack>.sqlite`) is on the stick, sorted by pack id. A list over 4 MiB (Full Wikipedia's, 255 MB) shows only the part above its article table.
- **The book pack is opt-in in release images.** `scripts/make-update.sh` builds its image with `--include-pack wikipedia-full` only. `--with-books` adds `--include-pack self-reliance` and builds the `pack-self-reliance` add-on. Until Donn's three calls on the pack are made (launch plan, "For Donn"), release images are built without it, and its add-on file is never published.

## Why

- `make-update.sh` put the self-reliance pack in every release image, and the pack (1,207 articles) was under the limit for its own list, so all 1,207 rows, each with its `https://www.gutenberg.org/ebooks/<id>` link, went into `LICENSES.md`, which is in the required `library-essentials` component. Every published full file, and every install from it, would then have put the Gutenberg rows on every stick, and the About page would have shown them, before Donn decided whether those links may appear there (call 1). Sticks without the pack would also list its credits.
- The reverse gap: the add-on `pack-self-reliance` held no credits at all, so a stick that got it as an add-on listed none of its books until a later full file brought a new `LICENSES.md`. `wikipedia-full`'s list arrived with its add-on, but the stick's `LICENSES.md` never named it and the app never served it.
- Keeping the notices in each pack's own file means an add-on brings everything its license needs. The alternative, writing `LICENSES.md` again on the stick when an add-on lands, would make the apply engine build library files, and `release.json` and `SHA256SUMS` would no longer match the update file.

## Follow-up

- No update file has been published, so no sold stick has an older `LICENSES-wikipedia-full.md` without notices. Rebuild the library's lists (`library-build licenses`, or let `make-stick.sh` do it) before the first release image.
