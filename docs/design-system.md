# Field Kit: the Prep Stick design system

Every UI change follows this file. The look is military and purpose-built: dark olive ground, one signal-orange accent, sharp corners, hairlines, condensed uppercase headings, monospaced labels.

- Mockups: `docs/design/field-kit/` (open the `.dc.html` files in a browser; they load fonts from Google Fonts, the app must not)
  - `Main.dc.html`: colors, type, components, rules
  - `Chat.dc.html`: chat screen, night mode
  - `Signal.dc.html`: "Prep Stick has stopped" screen and the lost-contact banner
  - `Library.dc.html`: library home, day mode
- Design canvas (private, owner only): https://claude.ai/artifact/7Kdc6v4UMd1KwPNwoFkRCZ
- Decision record: `docs/decisions/2026-11-15-field-kit-design-system.md`

Status: adopted and applied. The tokens live in `ui/src/app.css` (older names such as `--surface` and `--border` are aliases onto them); the fonts are bundled from `@fontsource` packages in `ui/src/main.ts`. The settings theme defaults to `dark` (Night); `light` is Day; `system` follows the computer.

## Rules

1. **Sharp.** Corner radius 0 to 2px. 1px hairlines, never shadows, gradients or glows.
2. **One orange.** Signal orange is the one main action on a screen (Send, Search, Unlock) and the citation markers. Never decoration.
3. **Status colors mean status only.** Green = ready/OK, amber = caution/checking, red = stop/error/lost. Each status chip also has a text label, never color alone.
4. **Caps for labels, sentence case for reading.** Headings, nav, labels, buttons and status chips are uppercase. Answers, articles, notes, help text and error explanations are sentence case: people read mixed case faster under stress.
5. **Offline fonts.** Fonts ship on the stick as woff2 (all OFL) and are embedded with the UI. No font CDN, no external requests.
6. **Night is the default.** Day mode is for sunlight and follows the settings theme.
7. **No AI tropes.** No emoji, no left-border callout cards, no cheesy "!" circles, no gradient washes. Warnings are a hairline panel with a colored top rule or bracket corners and a mono label.
8. **Accessible as drawn.** Text contrast at least 4.5:1, touch targets at least 44px, real `<button>`/`<a>`/`<label>`, `aria-label` on icon-only buttons, SVG icons `aria-hidden`.
9. **Plain copy.** The AGENTS.md writing rules still apply: no em or en dashes mid-sentence, plain words, no medical claims in UI copy.

## Tokens

Names are the CSS custom properties to use when the app is restyled.

### Night (default)

| Token | Value | Use |
|---|---|---|
| `--ground` | `#141512` | page background |
| `--panel` | `#1c1d19` | panels, inputs, chips |
| `--raised` | `#23241f` | user message, selected chip |
| `--line` | `#33342d` | hairlines, borders |
| `--line-strong` | `#4a4b42` | secondary button and input borders |
| `--text` | `#ecebe2` | main text |
| `--muted` | `#a3a396` | secondary text |
| `--dim` | `#8a8a7c` | timestamps, small labels |
| `--accent` | `#f26a1b` | signal orange, main action; text on it is `--ground` |
| `--ok` | `#9cc26a` | ready, from the library |
| `--caution` | `#e8b23a` | checking, general answer |
| `--danger` | `#ff6b5b` | error, stop, connection lost |

### Day

| Token | Value |
|---|---|
| `--ground` | `#dcdcc6` (sage paper) |
| `--panel` | `#e9e9d8` |
| `--line` | `#b9b9a2` |
| `--line-strong` | `#1b1c18` |
| `--text` | `#1b1c18` (ink) |
| `--muted` | `#4d4e44` |
| `--accent` | `#b4470c`; text on it is `#f4f3e8` |
| `--ok` | `#4f7a22` (text `#3d5a1e`) |
| `--caution` | `#8a6200` |
| `--danger` | `#b3261e` |

## Type

| Role | Font | Style |
|---|---|---|
| Display and headings | Barlow Condensed 700 | uppercase, letter-spacing 0.01 to 0.06em; page title 52 to 88px, section 26 to 30px |
| Buttons | Barlow Condensed 600/700 | uppercase, 17 to 19px, letter-spacing 0.06 to 0.08em |
| Labels, nav, data, status, citations | JetBrains Mono 400/500 | uppercase, 11 to 13px, letter-spacing 0.1 to 0.16em |
| Reading text | Barlow 400/500/600 | sentence case, 17px, line-height 1.55 to 1.6 |

Section labels use the pattern `02 // LIBRARY`. Data uses ` · ` as a separator: `CDC · PAGE 4`.

## Components

- **Header:** 64px, hairline bottom. Shield mark in orange plus "PREP **STICK**" in Barlow Condensed. Nav items are mono uppercase; the current one has a 2px orange underline. Right side: model chip, status chip, menu button.
- **Buttons:** 44 to 52px tall, radius 2px.
  - Primary: orange fill, dark text.
  - Secondary: transparent, `--line-strong` border.
  - Ghost: muted text, no border.
  - Danger: red text and border.
  - Icon: square, `--panel` fill, hairline border.
- **Status chip:** 24 to 36px tall, hairline border, an 8px square in the status color (outlined square for neutral), mono uppercase label: `READY`, `CHECKING ANSWER`, `LOCAL · NO INTERNET`, `CONNECTION LOST`.
- **Citation:** inline `[1]` in mono orange. Source chips: `--panel` fill, hairline border, `[1] CDC · VENOMOUS SNAKES`.
- **Panel:** `--panel` fill, hairline border. A panel the user must read gets 14 to 18px bracket corners (2px). The corners are `--text` normally and `--danger` for stop states.
- **Notice:** hairline panel with a 3px top rule in the status color and a mono label (`CAUTION // GENERAL ANSWER`), then sentence-case text.
- **Steps:** numbered `01 02 03` in mono orange. For instructions, use a hairline-ruled table: number, uppercase action, sentence-case detail.
- **Chat:**
  - User message: `--raised` block, right-aligned, under a `YOU · 08:42` label.
  - Answer: under a `PREP STICK · 08:42` label plus a status chip.
- **Sidebar list:** the selected item is `--panel` with a 2px orange left edge. Date groups use `LOG // TODAY` labels.
- **Category grid:** a hairline grid of cells, each with a mono number, a line icon, an uppercase title and a sentence-case line.
- **Stopped and lost contact:** see `Signal.dc.html`. The full screen is a red-bracketed panel: `CONNECTION LOST`, the heading `PREP STICK HAS STOPPED`, then the three steps to start again. The in-app version is a one-line banner with a red border.
- **Icons:** inline SVG, 24px viewBox, stroke 1.8 to 2.2, `stroke-linecap="square"`, no fill, `currentColor`.
