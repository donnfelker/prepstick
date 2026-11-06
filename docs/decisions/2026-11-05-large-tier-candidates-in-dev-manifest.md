# Both Large tier candidates in the dev stick manifest

- Date: 2026-11-05
- Status: accepted (dev stick only; the release manifest gets one Large model after the pick)

## Decision

`dev-stick/models/manifest.json` lists three models, the 4B first:

| id | file | tier | size_bytes | SHA-256 |
|---|---|---|---|---|
| `qwen3.5-4b-q4_k_m` | `Qwen3.5-4B-Q4_K_M.gguf` | standard | 2,740,937,888 | `00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4` |
| `qwen3.5-9b-q4_k_m` | `Qwen3.5-9B-Q4_K_M.gguf` | large | 5,680,522,464 | `03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8` |
| `gemma-4-12b-it-q4_k_m` | `gemma-4-12b-it-Q4_K_M.gguf` | large | 7,121,861,440 | `0a270ec9fe6b34f4a0d33992b6135117b484ebc4766ab76b51d4ae8c457e4c42` |

Both Large files come from Unsloth (`unsloth/Qwen3.5-9B-GGUF`, `unsloth/gemma-4-12b-it-GGUF`), as in `2026-11-05-model-source-unsloth.md`. The local SHA-256 of each matches the Hugging Face LFS hash. Both use `context_length` 16384 and `small_model_notice: false`.

Licenses: `Qwen/Qwen3.5-9B` model card `license: apache-2.0` with a LICENSE file; `google/gemma-4-12B-it` card `license: apache-2.0`, license link `ai.google.dev/gemma/docs/gemma_4_license`, which is the Apache License 2.0 page. The GGUF repos carry the same tags.

## Why

The eval has to run both candidates through the real launcher, which only starts models in the manifest. 16384 matches the Standard tier so all three answer with the same context budget.

## Follow-up

- With these entries, a launcher started on `dev-stick` without `--model` on a Large-tier host picks the 9B. Pass `--model qwen3.5-4b-q4_k_m` to test the Standard tier.
- After the Large pick, drop the other model from the release manifest (`make-stick` copies every model it lists; both together add 12.8 GB).
- The launcher applies Qwen's sampling flags (`--presence-penalty 1.5` and others) to Gemma too. Gemma's own recommended sampling was not tried.
