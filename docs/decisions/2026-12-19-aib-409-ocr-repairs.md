# OCR repairs and typed tables for AIB 409

- Date: 2026-12-19
- Status: accepted

## Decision

AIB 409 (Growing Your Own Vegetables, 1977) is a scanned book; its PDF has an OCR text layer. `scan::repair` fixes it before the split, in this order:

1. **Tables.** Four tables whose columns pdftotext scrambles were typed from the page images into `tools/library-build/data/aib409-tables.json`: the vegetable planting table (PDF page 6, 46 rows), the planting chart for vegetables (page 25, 49 rows, cool and warm season), the planting guide for beans and peas (page 75, 6 rows) and the cucurbit spacing and depth table (page 92, 7 rows). Each table names the first OCR line it replaces and the last (or the end of the page, for the planting chart); the fetch stops if a named line is not found. Each row is one sentence ("Beans, snap bush: 1/2 lb. of seed per 100 feet of row; rows 24-36 inches apart; plants 3-4 inches apart in the row; ready for use in 45-60 days."), so a passage holds whole rows.
2. **Exact fixes** (`sources::AIB_409_OCR`): 19 replacements, each checked against its page image and matched by its exact text, which must occur exactly once or the fetch stops. 16 are fractions where one OCR form stands for different values: `Vi` is 1/4 on pages 52, 53, 63, 70 and 127 and 1/2 on pages 59 and 115; `VA` is 3/4 on page 55; `y4` is 1/4 on page 67 and 3/4 on page 100; `%` is 1/2 on page 24 and 3/4 on pages 54, 58 and 116; `3%` is 3 1/2 and `iVz` 2 1/2 on page 81. Three are author names ("Kothryn" for Kathryn, "]." for "J." twice).
3. **Fraction rules** (`scan::fix_fractions`, tested): the forms that read one way everywhere they were checked. `V2` is 1/2, `V4` 1/4, `Vs` 1/8, with a leading whole number (`2V2` is 2 1/2, `iy2` and `II/2` are 1 1/2), and `pet` after a number is "pct".

The plan's `pi.` (plants) appears 10 times, all inside the typed tables, so none is left in the text. No fraction was left unsettled: every one the rules do not cover was checked on its page, and no `V2`, `V4`, `Vs`, `Vi` or `y4` is left in the fetched articles.

Left as is: other OCR noise ("suppHed", "v^ith", "transpainting"), photo captions and photographer names inside paragraphs, and author notes merged into the two-column text. Fixing those would need a hand-edited copy of the whole book.

## Why

The fractions are planting depths, spacing and fertilizer amounts, the numbers a gardener uses. A general rule cannot settle `Vi` or `y4`, which mean different fractions on different pages, so those are fixed one at a time against the page images and fail loudly if the source text changes. The tables are the book's most useful pages, and pdftotext reads their columns out of order, so typing them was the only way to keep each value with its vegetable.
