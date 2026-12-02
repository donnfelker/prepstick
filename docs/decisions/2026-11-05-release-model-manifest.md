# Release model manifest lives in packaging/models/

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05)

## Decision

`packaging/models/manifest.json` is the manifest release images use, and `packaging/models/sources.txt` maps each file to its download URL. `scripts/fetch-models.sh` downloads and checks size and SHA-256 against the manifest. Today it lists only the Standard tier model (Qwen3.5 4B, unsloth). `dev-stick/models/manifest.json` stays the local dev copy and may list candidates.

## Why

CI needs a manifest in git; `dev-stick/` is gitignored. The Large tier model is not chosen yet (plan, Phase 3 eval), and the two candidates add about 12.8 GB, so they stay out of release images until one is picked.

## Follow-up

When the Large tier model is chosen, add it to both files.
