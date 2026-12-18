# The models are called Scout and Ranger in the app

- Date: 2026-12-07
- Status: accepted

## Decision

- The app shows Qwen3.5 4B as **Scout** and Qwen3.5 9B as **Ranger**: in the header picker, Settings, the loading screen and the large model add-on's title.
- The real names stay easy to find. About has a "Technical specifications" card with the real model, file, size, context, license and SHA-256.
- `display_name` in `models/manifest.json` holds the product name. A new optional field, `base_model`, holds the real one. A manifest without it still loads.
- Model ids, file names, license files, tiers and `evals/gate.json` do not change, so saved settings, update files and gate entries keep working.

## Why

Donn wanted names that fit the product instead of "Qwen3.5 4B" in the picker. Scout and Ranger are short enough for the header and make no medical or survival claim. The other name pairs considered were longer, or read as a feature (Compass) or another brand (Tinder).

The real names are on About because the models are other people's work under Apache 2.0, and some owners want the details.

## Follow-up

- Trademark check on "Scout" and "Ranger" before launch: not done.
- Screenshots that show the old names in the picker need retaking.
