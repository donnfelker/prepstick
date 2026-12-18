# Settings shows which real model Scout and Ranger run

- Date: 2026-12-18
- Status: accepted. Adds to `2026-12-07-model-names-scout-ranger.md`.

## Decision

Settings has a "Model details" card under the model picker: one row per model on the stick that this computer can run, with the product name, the real model (`base_model`) and its license, for example "Scout: Qwen3.5 4B · Apache-2.0". It links to About for file names, sizes and SHA-256 checksums. The card is hidden when no model names a `base_model` (a library-only stick, or a stick made before the product names, whose display names already are the real names). The rows come from `modelDetails()` in `ui/src/lib/modelDetails.ts`.

## Why

People choose a model in Settings, so the real name belongs next to that choice, not only on About. About keeps the full specifications; Settings shows only the mapping. Putting the real name inside each picker row lost: the picker stays short and matches the header chip.
