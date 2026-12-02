# Safety gate results are tied to the exact GGUF file

- Date: 2026-11-05
- Status: accepted

## Decision

Each model entry in `evals/gate.json` carries the `file` and `sha256` of the GGUF the eval ran on (from `dev-stick/models/manifest.json`, the files the round 2 runs used). `scripts/make-stick.sh` puts a model on a stick only when its entry says `"passed": true` and its `sha256` equals the models manifest's `sha256` for that id. A pass for a different file is logged ("the gate passed a different file") and the model is left off, unless `--allow-unvetted-models`.

## Why

The gate was keyed by model id only. A re-quantized or re-downloaded file with the same id (a new Unsloth upload, another quant) would have inherited a pass it never earned. Answers differ between quantizations, so a safety result belongs to the bytes that were evaluated.
