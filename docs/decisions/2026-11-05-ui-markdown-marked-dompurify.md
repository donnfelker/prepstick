# UI renders markdown with marked and sanitizes with DOMPurify

- Date: 2026-11-05
- Status: accepted

## Decision

Model answers, library passages, and `library/LICENSES.md` are rendered with `marked` (GFM, line breaks on) and then sanitized with DOMPurify. Only `http:`, `https:`, `mailto:`, and `#` URLs survive. Images, iframes, SVG, forms, media, and inline styles are removed; markdown images render as text ("[image: alt, url]") so the page never loads a remote resource. `prep://library/<id>#<p>` links are rewritten to `#/library/<id>?p=<p>` inside a DOMPurify hook, so links in raw HTML are covered too. External links get `target="_blank" rel="noopener noreferrer"`.

## Why

marked is small (about 12 KB gzipped) and fast enough to re-render on each streamed delta. markdown-it is larger and needs plugins for the same output. Sanitizing after rendering, not before, is the only safe order, and DOMPurify is the standard choice with no extra dependencies.
