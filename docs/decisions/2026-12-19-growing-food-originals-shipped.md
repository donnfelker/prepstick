# Growing food manuals ship their original PDFs

- Date: 2026-12-19
- Status: accepted (Donn, 2026-12-19, in review of PR #13)

## Decision

The four growing food manuals (Peace Corps R0025, R0084, R0041 and USDA AIB 409) ship their original PDFs with every picture in them, in the pack's `originals/`, and each article links its PDF. `ship_original` is now true for the four entries in `sources.rs` (the default). This supersedes `2026-12-19-growing-food-text-only.md`.

The text is unchanged: the same 49 articles, byte for byte, except the `original` and `weight` lines (checked on 2026-12-19). The Peace Corps photo credit lines stay out of the text, where they were noise; they stay next to their pictures in the PDFs.

Size: the four PDFs are 34.1 MB (R0025 4.6 MB, R0041 10.3 MB, R0084 14.2 MB, AIB 409 5.0 MB), on every stick that has Essentials.

## Why

Donn's call in review: the project is open source and he accepts the photo credits as they are. The pictures (garden layouts, tools, rabbit hutches, terraces) are part of what the manuals teach, and the text-only build left them out.

The credits that the text-only record held back are still in the PDFs, and nobody checked them:

- Peace Corps: photos credited "Photo c/o creativecommons.org" with no license named (R0025 24 times, R0084 20, R0041 12).
- AIB 409: photos credited to named photographers, among them Don Normark (credited as a freelance photographer), William E. Carnahan, Fred S. Witte, Allan Stoner, Terence O'Driscoll and Darrow M. Watt.

The project's open-source license covers its own code and writing; it does not change the copyright of a photo by someone else. Shipping these is Donn's accepted risk, recorded here.

The pesticide rule (`2026-12-19-growing-food-pesticide-rule.md`) works on the text that search and the model read. The PDFs are whole, so R0025's "Sprayers" and "Spraying" sections and the pesticide sentences of AIB 409 are in them for a reader who opens the original. The model never reads the PDFs.

## Follow-up

- If an owner of one of these photos objects, set `ship_original: false` on that manual and fetch again.
