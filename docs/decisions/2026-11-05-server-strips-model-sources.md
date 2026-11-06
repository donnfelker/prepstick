# The server holds back and cuts any model-written "Sources:" section

- Date: 2026-11-05
- Status: accepted

## Decision

While streaming, the server holds back the current line when it could be the start of a sources heading: a short line (at most 5 words before any colon) made only of heading words, with at least one of `sources`, `source`, `references`, `reference`, `citations`, `citation`, `bibliography`, plus optional lead words like "your", "the", "used" and markdown markers. Examples: "Sources:", "**Your sources:**", "## References", "Sources used:". Once such a line is complete, everything from it onward is dropped. At the end the kept text also goes through `citations::strip_model_sources`. A line that only starts with the word, like "Source water should be clear", streams normally.

A real run against Qwen3.5 4B wrote "Your sources:", which a first-word-only rule missed; the lead words cover that.

## Why

docs/api.md promises the `delta` stream never shows the model's own sources. Stripping only at the end would flash the section in the UI. Holding back only the last partial line keeps streaming smooth.
