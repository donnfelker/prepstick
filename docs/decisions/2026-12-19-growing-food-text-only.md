# Growing food manuals ship as text only

- Date: 2026-12-19
- Status: superseded by 2026-12-19-growing-food-originals-shipped.md

## Decision

The three Peace Corps manuals (R0025, R0084, R0041) and USDA AIB 409 ship as text only: no original PDF in `originals/`, no `original` link on their articles, no pictures. A new `Manual::ship_original` field (true by default, so the Army and FEMA manuals keep their originals) controls this; `gov::manuals` skips `save_original` and the page cut when it is false and prints "text only".

The Peace Corps photo credit lines ("Photo c/o creativecommons.org", "Photos c/o ...") are dropped from the text (`Manual::drop_lines`), since the pictures they credit are not shipped.

To turn the originals back on: check the photo credits below, set `ship_original: true` on the cleared entries in `sources.rs`, and fetch `peace-corps` and `usda-garden` again. The open review is listed in `docs/library-sources.md`, "License exception for pictures (review)".

## Why

- Peace Corps: some photos are credited "Photo c/o creativecommons.org" (R0025 24 times, R0084 20, R0041 12) with no license named. They could carry an NC term, which the build refuses for anything it ships.
- AIB 409: the plan expected no credit lines in its OCR text, but several photos carry named photographer credits: Don Normark (credited as a freelance photographer), William E. Carnahan, Fred S. Witte, Allan Stoner, Terence O'Driscoll, Darrow M. Watt. Some may be USDA staff, but a freelance photographer's picture is not a federal work by default. The same rule as Peace Corps applies until someone checks: text only.

The text itself is the agencies' own writing and is public domain. Shipping the PDF and dropping its pictures was weighed: it needs a picture-removal step in the PDF pipeline the project does not have, and the text already holds everything search and citations use.
