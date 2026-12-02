# MedlinePlus is its own pack, pending legal review

- Date: 2026-11-05
- Status: accepted

## Decision

MedlinePlus health topic summaries and medical test pages are built as a separate pack (`medlineplus`, "MedlinePlus") instead of inside Essentials, so they can be kept or dropped with one switch: include or leave out its folder in the `library-build build` command. MedlinePlus text is not used in any eval.

## Why

The lead asked for this after the eval agent saw a MedlinePlus page saying content may not be used for "testing, evaluating, or improving AI systems". On 2026-11-05 that sentence appeared in the A.D.A.M., Inc. (Ebix) copyright notice on Medical Encyclopedia pages (`/ency/`). The health topic page and the "Linking to and Using Content from MedlinePlus" page did not have it, and the usage page lists "Summaries on health topic pages" and "Medical test information" as public domain. The library already refuses `/ency/` and `/druginfo/meds/`. Both texts are quoted verbatim in `docs/library-sources.md`. Keeping the pack separate costs nothing and leaves the call to Donn's legal review.
