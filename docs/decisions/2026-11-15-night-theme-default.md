# Night is the default theme

- Date: 2026-11-15
- Status: accepted

## Decision

`Theme::default()` is `Dark`, shown in Settings as "Night". "Day" (`light`) and "Match this computer" (`system`) stay as choices. A page with no theme set yet renders Night.

## Why

Field Kit (`docs/decisions/2026-11-15-field-kit-design-system.md`) is a night-first design, and a dark screen suits low light and a laptop on battery. Before this, the default was `System`, so a computer set to light mode showed the light theme.

## Follow-up

A stick whose `data/settings.json` already says `"system"` keeps following the computer until the user picks Night.
