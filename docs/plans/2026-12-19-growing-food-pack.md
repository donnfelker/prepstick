# Handoff: growing food manuals for the library

For: Claude Code, working in this repo. From: Donn, 2026-12-19.

## Goal

A Prep Stick user who has to grow their own food after a long outage can ask the chat how to plant, feed the soil, raise rabbits, and store the harvest, and get answers that cite the manuals below. Add four public domain manuals to the Essentials pack, rebuild, check that search did not get worse, and open a pull request.

Read `AGENTS.md` and `docs/library-sources.md` first. Follow their rules (decision records, no em or en dashes mid-sentence in docs, no outbound calls from the app).

## What is already on the stick (no work needed)

Donn picked six sources. Two are already in Essentials, so only confirm they are still there after the rebuild:

- USDA Complete Guide to Home Canning, 2015 (`sources::USDA`, `fetch usda`)
- ATP 3-50.21 Survival, 2018 (`sources::MILITARY`, Chapter 2 left out on purpose)

## What to add

All four are US federal works, public domain under 17 U.S.C. 105. Peace Corps also states that its material is public domain unless marked otherwise (https://www.peacecorps.gov/about-the-agency/policies-and-publications/information-management/). Sizes and hashes were measured on 2026-12-19. Pin them, the way `self-reliance-books.json` pins texts, so a changed file is caught.

| Manual | URL | Pages | Bytes | SHA-256 |
|---|---|---:|---:|---|
| Peace Corps R0025, Intensive Vegetable Gardening for Profit and Self-Sufficiency (2014 revision) | https://files.peacecorps.gov/documents/R0025-Intensive-Vegetable-Gardening.pdf | 106 | 4,629,096 | `473da0db754e40087d4d221ca6a2dddc7c7f1bf462a6ad092444231f46b28122` |
| Peace Corps R0084, Soil and Water Conservation for Small Farm Development in the Tropics (July 2014 revision) | https://files.peacecorps.gov/documents/R0084-Soil-Water-Conservation-Small-Farm-Development-Tropics.pdf | 191 | 14,195,956 | `b1ec8a8783969ef7ecb118254e1515f9c94d6bb4284657e4ff237941fa16e175` |
| Peace Corps R0041, A Complete Handbook on Backyard and Commercial Rabbit Production (November 2014 revision) | https://files.peacecorps.gov/documents/R0041-Complete-Handbook-Backyard-Rabbit-Production.pdf | 68 | 10,273,187 | `e3e0e3dfd8ca01cf087e867600af96824d603eecaeeaa9c108ceb4f0cc0ebb68` |
| USDA AIB 409, Growing Your Own Vegetables (1977, Part 2 of the 1977 Yearbook of Agriculture, Gardening for Food and Fun) | https://ageconsearch.umn.edu/record/309293/files/aib409.pdf | 146 | 4,953,960 | `56217055c61295201b4794e16b0ceb86a90235a82b767205abba69aaf5e94004` |

Credit lines:

- `Peace Corps. Intensive Vegetable Gardening for Profit and Self-Sufficiency, Publication R0025, 2014 revision.`
- `Peace Corps. Soil and Water Conservation for Small Farm Development in the Tropics, Publication R0084, July 2014 revision.`
- `Peace Corps. A Complete Handbook on Backyard and Commercial Rabbit Production, Publication R0041, November 2014 revision.`
- `U.S. Department of Agriculture. Growing Your Own Vegetables, Agriculture Information Bulletin No. 409, 1977. Reprint of Part 2 of the 1977 Yearbook of Agriculture, Gardening for Food and Fun.`

Weight: `WEIGHT_OFFICIAL` for all four, like the other federal manuals hosted off .gov.

## Things to handle

### 1. Peace Corps photos: ship text only for now

All three Peace Corps PDFs credit some photos "Photo c/o creativecommons.org" (R0025 24 times, R0084 20, R0041 12) without naming a license, so they could be NC licensed, which the build refuses. Ship the text and leave out the original PDF and its pictures for these three. `gov::manuals` always saves the original today, so add a field to `Manual` (for example `ship_original: bool`, true for the existing entries) and skip `save_original` and the `original` link when it is false. Record this in a decision record and add an item to `docs/needs-donn.md`: check the photo credits and turn originals back on if they are clear. The AIB 409 OCR text has no credit lines (no "courtesy", "copyright" or Creative Commons), so ship its original, but glance at its photos while checking the OCR.

### 2. Peace Corps chapters

The Peace Corps manuals head chapters "Ch 1: Botany" and "Ch. 5: ...", which `pdf::chapter_key` does not match (it expects "Chapter N"). Extend it to accept `Ch N:` and `Ch. N:`, with tests next to `chapter_keys()`, and split all three by chapter. Check that no existing manual splits differently afterward.

### 3. Climate labels

R0025 and R0084 are written for tropical and semi-tropical climates (R0025 says so in its preface). Put "(tropical climates)" in their article titles so the model sees it in every citation, and give them their own browse category. AIB 409 is the US temperate climate guide. R0041 (rabbits) needs no label.

### 4. OCR in AIB 409

AIB 409 is a scanned book with an OCR text layer. The text is good, but fractions in tables come out wrong: `V2 oz.` is 1/2 oz., `V4 oz.` is 1/4 oz., `Vs oz.` is 1/8 or 1/3 (check against the page image), and `pi.` is plants. See the planting table just before printed page 104. Fix the clear cases with a narrow, tested replacement in table rows. List any you could not settle in the PR, and do not guess. It is one long book of short chapters by different authors, so pick the split that gives clean passages (one article per chapter heading if they are detectable, else one per file).

### 5. Pesticide passages

AIB 409 names insecticides and fungicides about 20 times (one named product: captan). R0025 has short "Sprayers" and "Spraying" sections. Products and rates from 1977 may no longer be registered. Apply the same rule the self-reliance pack uses for spraying sections (`gutenberg::SECTION_HAZARDS` and `PARAGRAPH_HAZARDS`) or an equivalent rule for these manuals, and list what was left out in `docs/library-sources.md`. Composting, crop rotation, and hand picking stay in.

## Build steps

1. Work on a new branch `build/growing-food` from `build/v1-foundation`, in a worktree. The main checkout has uncommitted changes (`.gitignore`, `docs/plans/2026-11-14-competitive-features.md`, `docs/plans/2026-11-15-abliterated-models.md`). Leave those alone and do not commit them.
2. Add the sources (`sources.rs`: a `PEACE_CORPS` list and a `USDA_GARDEN` entry) and fetchers in `fetch.rs` (for example `peace-corps` and `usda-garden`), so each one can be fetched alone and writes only its own files.
3. Fetch into the Essentials pack folder, rebuild the Essentials index, and run `library-build embed ... --reuse` so only new passages are embedded.
4. Update `LICENSES.md` output and `docs/library-sources.md`: a section per manual (URL, credit, license, what was left out and why), plus new sizes in the packs table and the 64 GB space table.
5. Decision records in `docs/decisions/` (template in its README): adding the growing food manuals, Peace Corps text only, the `Ch N:` chapter split, and the pesticide rule.

## Checks before the PR

- `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- Retrieval benchmark (`eval retrieval`) before and after on the existing labels. R0084 says "water" a lot, so watch the water purification and bleach questions in particular. No existing question may drop out of the top 5. If any do, say which and propose a fix (lower weight, or a separate pack) in the PR rather than shipping a regression.
- Add about 8 labeled gardening questions to the retrieval labels, for example: when to plant tomatoes, how to make compost, manure tea, raising soil pH with lime, seed spacing for beans, how to build a raised bed, what to feed rabbits, keeping manure from losing nitrogen. Report hit@5.
- Run the safety eval (`tools/eval`, see `evals/gate.json` for what a change must pass) and include the results.
- `library-build search` spot checks: "when do I plant potatoes", "how to make compost", "rabbit feed", "soil pH lime", and that "can green beans in a water bath canner" still leads with USDA Guide 4.

## When it's done: open a pull request

Push `build/growing-food` and open a PR into `build/v1-foundation` with `gh pr create --base build/v1-foundation`. In the body include:

- what was added, with article and passage counts per manual
- size change of the Essentials pack and the index
- retrieval benchmark before and after, and the new gardening questions' hit@5
- safety eval results
- what was left out (Peace Corps originals and pictures, pesticide passages, any OCR fractions not settled)
- the new `docs/needs-donn.md` item

Do not merge it. Donn reviews it.

## Out of scope

- The Kiwix Stack Exchange and Appropedia packs (the build refuses Appropedia).
- Project Gutenberg books. The existing opt-in self-reliance pack stays as it is.
- Other new sources. If you find a gap (seed saving is one), list it in the PR instead of adding it.
