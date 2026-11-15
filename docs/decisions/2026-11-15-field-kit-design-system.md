# Field Kit design system

- Date: 2026-11-15
- Status: accepted

## Decision

Prep Stick's UI uses the Field Kit design system in `docs/design-system.md`, with mockups in `docs/design/field-kit/`:
- **Colors:** dark olive ground and one signal-orange accent, plus a sage-paper day mode.
- **Fonts:** Barlow Condensed headings, JetBrains Mono labels and Barlow reading text, all OFL and bundled for offline use.
- **Shapes:** sharp corners and hairlines.

## Why

Donn asked for a look that is military and purpose-built for survival. The references were SteelHaul, Strategic Front, Entropy and the Nexa drone console. The old UI was a soft generic web look, and its yellow restart warning read as cheesy.

Sentence case stays for reading text, because all-caps paragraphs are slower to read under stress. Fonts are bundled because the app makes no outbound calls.

## Follow-up

- Restyle `ui/` to the tokens: header, chat, library, reader, notes, map controls, settings, lock and pairing screens, and the stopped and lost-contact screens.
- Add the woff2 files and their OFL licenses to the stick's license folder.
