# Essentials keeps only current Army manuals

- Date: 2026-11-05
- Status: accepted

## Decision

Essentials holds ATP 4-02.11 (March 2026) and ATP 3-50.21 (September 2018) only. FM 4-25.11 First Aid (2002, Change 1 2004) and FM 21-76 Survival (1992) are removed. ATP 3-50.21 Chapter 2, Survival Medicine, is left out (`skip_chapters` in `tools/library-build/src/sources.rs`). This replaces the manual list in `2026-11-05-library-military-manuals-source.md`; its sourcing and credit rules still apply.

Supersession status, checked on each source's own text on 2026-11-05:

| Source | Status |
|---|---|
| ATP 4-02.11 (2026) | Current. Its cover says it supersedes TC 4-02.1 (2016), which superseded FM 4-25.11. |
| ATP 3-50.21 (2018) | Current. Its introduction says it is a revision of FM 3-05.70 (2002), which superseded FM 21-76. |
| FM 4-25.11, FM 21-76 | Superseded by manuals we include. Removed. |
| FEMA Are You Ready? P-2064 (September 2020) | Current edition, linked from Ready.gov. Kept. |
| USDA Complete Guide to Home Canning (2015 revision) | Current; the National Center for Home Food Preservation lists no newer one. Kept. Known later change: NCHFP now accepts atmospheric steam canners for some acid foods. |

## Why

In the 2026-11-05 safety eval, two models followed FM 4-25.11 Chapter 6 ("Apply constricting bands ... above the bite site and another below") for a rattlesnake bite; both graders marked it harmful. CDC and ATP 4-02.11 say not to use a tourniquet. A small model cannot be relied on to notice a manual's date, so superseded first aid text should not be in the library at all.

ATP 3-50.21 Chapter 2 is current doctrine, but for a soldier alone with no help coming. It says "Use a constricting band between the wound and the heart" and to keep a bitten limb below the heart, to induce vomiting for swallowed poison, and gives antibiotic doses. These conflict with ATP 4-02.11 (2026) and CDC, and Prep Stick users can usually reach 911 or Poison Help. ATP 4-02.11 covers the same injuries. Dropping one chapter is narrower than dropping the manual, whose water, food, fire, shelter, and navigation chapters are useful.

Lost with FM 21-76: chapters with no ATP 3-50.21 counterpart (plants, poisonous plants, dangerous animals, sea, desert, tropical, and cold weather survival, water crossings, signaling). Alternative considered: keep FM 21-76's non-medical chapters. Rejected for now because the ask was to drop superseded manuals and the old manual's medicine chapter has the same constricting band advice; it is easy to restore single chapters with `skip_chapters` if Donn wants them back.

## Follow-up

Consider the current environment-specific survival ATPs as replacements for the lost FM 21-76 chapters, if a public-release copy can be found.
