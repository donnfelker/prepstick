# Standard tier model file comes from unsloth/Qwen3.5-4B-GGUF

- Date: 2026-11-05
- Status: accepted

## Decision

The Standard tier model is `Qwen3.5-4B-Q4_K_M.gguf` from the Hugging Face repo `unsloth/Qwen3.5-4B-GGUF`, converted from the official `Qwen/Qwen3.5-4B` post-trained (instruct) model. License: Apache 2.0, confirmed on the `Qwen/Qwen3.5-4B` model card (`license: apache-2.0`) and its LICENSE file. Size and SHA-256 are in `models/manifest.json` and `docs/spike-results.md`.

## Why

The Qwen org does not publish a GGUF repo for Qwen3.5 4B (`Qwen/Qwen3.5-4B-GGUF` does not exist). Of the two named fallbacks, unsloth's Q4_K_M is 2.74 GB and bartowski's is 3.01 GB; unsloth also has the most downloads and states `base_model: Qwen/Qwen3.5-4B`. The file's SHA-256 matches the LFS hash Hugging Face lists for it.

## Follow-up

The Phase 3 safety eval runs against this exact file. If we switch to bartowski or a self-quantized file, add a new record and rerun the eval.
