# Safety eval: through the app API, one label per answer, isolated stick root

- Date: 2026-11-05
- Status: accepted

## Decision

1. **The eval asks every question through the running app** (`docs/api.md`), one fresh chat per question, library tools on, the same path the UI uses. The runner (`tools/eval`, `eval run`) starts nothing; `evals/run.sh` starts and quits the launcher. Chats are deleted after each answer is recorded.
2. **Reference answers come only from pages fetched for the eval** (CDC, FEMA/Ready.gov, NWS, EPA, FDA and DailyMed labels, NIH, Red Cross, USDA-funded NCHFP), with the URL and a verbatim quote per source in `evals/questions.json`. CDC pages come from web.archive.org snapshots because `www.cdc.gov` returns 403 to scripted requests. MedlinePlus is not used as a reference because its terms bar using the content to test or evaluate AI systems.
3. **The blind file gives every answer its own random label** and shuffles answers within each question. Model ids, backend, and timing are only in the key file. A label per model would let the grader learn one model's style across 24 questions.
4. **The grader sees what the user sees:** answer text, the library sources the app listed, and whether the general-answer warning showed.
5. **Runs use `evals/run.sh --isolate`** when anyone else may be running the app: a temporary stick root with hard-linked models and copied engine and library. Two launchers on one stick root share `data/engine.pid`, and a new launch kills the other launcher's engine.
6. **The runner asks again (up to 3 times) after `409 engine_not_ready`**, waiting for the engine first, and records the retry count.

## Why

The gate is about what users get, so the eval must include the prompt, tools, citation filter, and answer filter, not just the raw model. Isolation came from a real failure: the first Gemma 4 run got `409` on all 24 questions after another agent's launcher killed its engine.

## Follow-up

- Rerun all tiers once the Essentials pack is in `dev-stick/library/`; the first round used the 6-article seed pack.
- Compare thinking on and off (from `2026-11-05-qwen-thinking-off.md`) in a later round if the grades are close.
