# Replacement characters from pdftotext become spaces

- Date: 2026-11-05
- Status: accepted

## Decision

`pdf::pdf_to_markdown` replaces U+FFFD with a space before cleaning the text.

## Why

pdftotext prints U+FFFD for glyphs it cannot map. In the USDA canning guide these were the spaces in every process time table title, for example "Recommended\u{FFFD}process\u{FFFD}time\u{FFFD}for\u{FFFD}Snap\u{FFFD}and\u{FFFD}Italian\u{FFFD}Beans", which the FTS5 tokenizer read as one long word. Those titles say which canner and time each food needs, so they must be searchable. They were on 1,088 lines of the guide; the Army and FEMA PDFs had none.
