# PDF chapter split: "Ch N:" headings, numbered appendices, contents pages

- Date: 2026-12-19
- Status: accepted

## Decision

`pdf::chapter_parts` (used by `chapter_key` and `split_chapters`) also accepts the Peace Corps short form:

- `Ch 1: Botany` and `Ch. 5: Soil Preparation for Intensive Gardening` start chapters. They are named "Chapter N" in titles ("Chapter 1: Botany"). The short form counts only with the colon and a name after it, so "Ch 1 shows the parts of a plant" in prose, a bare "Ch. 5:", "Ch 5 Soil" and "Chap 5: Soil" do not start a chapter.
- A colon after the number separates the name even when it is mixed case ("Appendix A: Useful Information for Planting Vegetables").
- Appendices may be numbered with one or two digits in the colon form (`Appendix 1: Resources`) or alone on a heading line (`## Appendix 1`); "Appendix 1 lists the tools" does not count.

Two more changes for these manuals:

- `Manual::skip_pages`: PDF pages whose text is left out, used for the tables of contents (R0025 pages 5 to 7, R0084 and R0041 pages 5 and 6). The pages are blanked, not removed, so page numbers stay right.
- The size check that drops a chapter heading with almost no text under it (a contents entry, `MIN_BODY`) no longer counts heading lines as text. R0084's contents page lists each chapter's section headings, so its "Ch 7" entry passed the check, became an article of its own, and the real Chapter 7 and the appendices were merged into Chapter 6.
- `MdOptions::mixed_case_headings` (off by default, on for the Peace Corps manuals): a short capitalized line (1 to 8 words, no sentence punctuation, not a figure or table caption) after a finished paragraph and before a line of prose of at least 5 words becomes a `###` heading. The Peace Corps manuals set their section headings in mixed case ("Sprayers", "Crop Rotation"), which the all-caps rule misses; the pesticide rule needs them to find sections. The 5-word check keeps table cells ("Cabbage" above "Broccoli") from becoming headings: 361 headings in the three manuals instead of 872.

Tests: `chapter_keys()`, `contents_entries_with_heading_lists_are_dropped`, `mixed_case_headings` in `pdf.rs`.

## Why

The plan asked for the `Ch N:` split and a check that no existing manual splits differently. Checked by fetching `army`, `fema` and `usda` with the old and new code into separate folders (`--date 2026-12-19`, same cached downloads): every markdown file is byte for byte the same. The one other difference is `originals/army-atp-3-50-21.pdf`, 32 bytes apart: qpdf writes a new document `/ID` on each cut, and the extracted text is the same.

Alternatives that lost: splitting the Peace Corps manuals by a custom list of page ranges (breaks when a revision moves pages), and one article per manual (R0084 alone is 0.34 MB of text, and a citation would not say which chapter).
