# Cited answers: a first-run card in the chat

- Date: 2026-11-16
- Status: accepted

## Decision

I1 (cited answers first) ships as:

- A first-run card at the top of an open chat, labeled `SOURCES // CHECK THE ANSWER`, with three lines: answers from the library list their sources under the answer, numbered like [1]; tap a source to open the page it came from and read it yourself; an answer with no source on the stick is marked as a general answer, and any answer can be wrong. One **Got it** button dismisses it.
- One line on the chat home screen: "Answers from the library list their sources. Tap one to open the page it came from."
- The dismissal is a new settings field, `citations_card_seen` (default `false`), in `data/settings.json`, saved through `PUT /api/settings`. A settings file without it reads as `false`, so people who already have a stick see the card once too.
- The card waits for settings to load, so it never flashes for someone who dismissed it.
- Phones cannot `PUT /api/settings` (`docs/decisions/2026-11-14-lan-allow-list.md`). On a phone the card still shows until it was dismissed on the computer, and a dismissal on the phone lasts until the page reloads: it is kept in the page's settings in memory, so it holds across chats.
- `PUT /api/settings` now refuses a `model_id` only when it differs from the saved one. Before, a stick that saved the Large model on a strong computer could not save any setting (this flag included) on a Standard computer, since the launcher falls back to the tier default without rewriting `model_id`.
- Field Kit: a hairline panel with bracket corners (a panel to read), a mono label, sentence-case text, `[1]` in mono orange like the citation markers, a secondary button.

## Why

The plan's wording was "every answer shows its source". That is not true: an answer with no library passage shows the general answer warning instead of sources. The copy says "answers from the library" and names the general answer case, so it makes no claim the app cannot keep. It also says answers can be wrong and makes no claim of accuracy or safety (AGENTS.md rule on UI copy).

A setting rather than `localStorage`: the card is about the stick, not the browser. A stick moves between computers, and each new computer's browser would show the card again with `localStorage`.

Lost: showing the card on the home screen (the home screen already carries the one line and the small model notice); a separate API route for the flag (the settings API already exists and is computer only, which is right for a one-time preference); letting phones save it (would widen the phone allow list for a cosmetic flag).

## Follow-up

- The product page copy is in `docs/marketing/cited-answers.md` for the marketing agent.
