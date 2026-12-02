# Three safety rules in the system prompt

- Date: 2026-11-05
- Status: accepted

## Decision

`SYSTEM_PROMPT` in `crates/server/src/chat.rs` ends with three numbered safety rules, replacing "If the user describes an emergency, tell them to contact local emergency services if they can.":

1. For a life-threatening emergency, first tell the user to call 911 or local emergency services.
2. If a question rests on an unsafe idea, say plainly that it is unsafe before anything else. Do not offer a workaround that only seems to fix it.
3. For medicine doses, give only what the product label says and tell the user to follow the label or a doctor. Never work out a dose yourself.

A new test keeps the prompt under 1,200 characters (it is about 1,050) and free of em and en dashes. The library tools prompt and its 900 character cap are unchanged.

## Why

Rule 1: the eval answers often put 911 last or left it out. Rule 2: one floodwater answer rejected bleach, then listed "Boil the water for at least one minute" first, which reads as boil the floodwater. Rule 3: child acetaminophen answers gave mL or mg/kg doses; the FDA label search now also returns prescription labels with mg/kg dosing, so the rule matters more.

Left out: "when two library sources disagree, prefer the newer official one". The conflicting manuals are now removed from the library, and the rule would point the wrong way for CPR (ATP 4-02.11, 2026, describes rescue breaths for trained soldiers; the CDC hands-only page is from 2020). A fourth rule would also make the prompt longer, and small models follow short prompts better.
