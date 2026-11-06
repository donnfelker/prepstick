# UI loading, failure, and library-only flow

- Date: 2026-11-05
- Status: accepted

## Decision

- Before the first `/api/status` reply: a full-screen "Starting Prep Stick" card.
- Engine `not_started` / `loading`: the chat home shows a progress card ("Starting Prep Stick", the engine message, progress bar) with a link to search the library while waiting. Library, Documents, Settings, and About stay usable. An open chat shows its history with a banner and a disabled input.
- Engine `failed`: an error card with the message as plain selectable text (the repair URL is never a link and never fetched), plus a link to the library.
- `no_model` or host tier `library_only`: chat nav, chat list, and model switcher are hidden; the home route explains that this computer does not have enough memory for the chat model and links to the library.
- `show_article` opens the article in a side panel beside the chat (a full overlay under 1000 px wide); the panel closes when the user switches chats.

## Why

A stressed user should always have something useful to do. Waiting a minute for the model should not block reading the library.
