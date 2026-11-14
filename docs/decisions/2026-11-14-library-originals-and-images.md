# Library originals: source PDFs with page numbers, images for HTML pages

- Date: 2026-11-14
- Status: accepted

## Decision

**PDF sources** (Army manuals, FEMA Are You Ready?, USDA canning guide) ship as files in their pack: `library/packs/<pack>-<date>/originals/<name>.pdf`. Each passage records the PDF page it starts on (1-based physical page, the one `#page=N` opens, not the printed page number). "View original page" opens the PDF in a new browser tab at that page with the browser's built-in PDF viewer. Our server serves the file from the stick; nothing goes to the network.

- `pdftotext` already splits pages with form feeds. `library-build` writes a `<!-- page N -->` line into the article markdown where each page starts (after the paragraph in progress when a paragraph runs across a page break), and every chapter article starts with the page it begins on. The markdown copies on the stick keep these lines; markdown viewers hide them.
- Chapters left out for safety are cut out of the shipped PDF too, so the stick never carries text the library dropped on purpose. ATP 3-50.21 Chapter 2 (Survival Medicine, `docs/decisions/2026-11-05-library-current-manuals-only.md`) is removed with `qpdf --pages` at build time, and the recorded page numbers point into the trimmed file. `qpdf` is a build-time tool only (`brew install qpdf`), needed only for a manual with `skip_chapters`.
- Front matter key `original: originals/<file>.pdf` names the file. The builder checks that it exists in the pack, is a PDF, and has a plain file name, and copies only referenced files.

**HTML sources** (Ready.gov, CDC, EPA, the first aid pages) keep the pictures that belong to the page text. The fetcher downloads each one into `packs/<pack>-<date>/images/<sha256 prefix>.<ext>` and writes it into the markdown as its own block: `![alt text](images/<file> "<original image URL>")`. The reader shows it inline at that spot with its alt text. Kept only when all of these hold:

- the image is on the same host as the page (www.ready.gov, www.cdc.gov, www.epa.gov, www.nhlbi.nih.gov); archived pages (web.archive.org) get no images;
- PNG, JPEG, GIF, or WebP, checked by the file's first bytes, 2 KB to 3 MB; no SVG (an SVG opened on its own can run script);
- not site chrome: theme, profile, module, icon, and logo paths are skipped, and so are images inside lists and tables;
- not the CDC page header photo (`#page-summary-image`): these are decorative and most are licensed stock photos;
- the file name has no stock agency mark (Getty, iStock, Shutterstock, Adobe Stock, Dreamstime, Alamy).

Alt text is kept as the page gives it; placeholder alt text ("feature img") becomes empty, which marks the picture as decorative.

**Passage text does not change.** Page lines and image lines are taken out before passages are stored, so search, the model tools, citations, and the vectors see the same text as before. A passage stores its page in `passages.page` and its pictures in `passage_images(pid, ord, path, alt, at)`, where `at` is the paragraph number in the passage text the picture comes before.

**Schema version 3** adds `articles.original`, `passages.page`, and `passage_images`. The app reads versions 1 to 3: a version 2 bundled index still works, with no originals and no pictures (it is read-only and immutable, so it is not migrated; rebuild it with `library-build build` to get them). A documents index is migrated in place (new nullable column and empty table). An index with a newer version is refused with a message that names both versions and says to use a library built for this app.

**Vectors are reused, not rebuilt.** `library-build embed --reuse <old vectors.bin> --reuse-index <old library.sqlite>` copies the stored vector of every passage whose title and text are byte for byte the same in the old index (same model SHA-256 and quantization required) and embeds only the rest. A rebuild that changes a few thousand passages takes about a minute instead of 40. `make-stick.sh` uses the source library's vectors this way when it rebuilds the index.

**Server routes** (behind the session guard like everything else):

- `GET /library/files/<pack>/originals/<file>` and `GET /library/files/<pack>/images/<file>`: the file, with byte range requests, an ETag, and a content type from a fixed list (PDF and the four image types). The pack must be one in the index, the path must be one of those two folders with a plain file name, and the file must be a regular file (no symlinks).
- `GET /library/original/<article id>?p=<passage>`: `303 See Other` to the PDF with `#page=N` for that passage. This is the link the reader and chat sources use, so a link saved in a chat still works after the pack is rebuilt.

## Why

Pictures and page layout carry information the text loses: canning tables, bandaging steps, the bleach table, rash photos. The browser's PDF viewer is on every computer we target, so serving the file costs no code and no new dependency; PDF.js would add about 3 MB and a worker. Recording the page at build time is cheap and exact, since `pdftotext` already reports pages.

Keeping markers out of passage text keeps search and the vectors identical, so the 470,000 WikiMed vectors do not need recomputing and the retrieval eval results still hold.

Alternatives that lost:

- Page images (rendering every PDF page to PNG): much larger than the PDFs and loses text selection.
- Inline images as markdown in the passage text: the model and search would see file names and alt text; every passage with a picture would need a new vector.
- Shipping CDC pages' header photos: about 350 of them, decorative, and CDC licenses many from stock agencies.

## Licenses

Every original and picture comes from a US federal agency page or document: public domain in the US (17 U.S.C. 105). `LICENSES.md` lists each original file and each picture with its source URL.

**Exception to review:** federal pages sometimes show licensed stock photos without a credit line next to the picture. CDC says some of its images are licensed for CDC use only. The filters above remove header photos and stock-named files, but a stock photo with a plain file name inside a CDC or Ready.gov article could remain. These pictures are listed for Donn's legal review (per-image URLs are in `LICENSES.md`); `library-build fetch` takes `--no-images` to build packs with none.

## Follow-up

- User documents: a PDF the user adds could also open at the passage's page. Not done here (the runtime PDF text extractor does not report pages).
