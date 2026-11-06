# Run Qwen3.5 with thinking off

- Date: 2026-11-05
- Status: accepted

## Decision

Start `llama-server` with `--reasoning off`, and use Qwen's non-thinking sampling defaults: `--temp 0.7 --top-p 0.8 --top-k 20 --min-p 0 --presence-penalty 1.5`. The app server must not forward client-supplied `chat_template_kwargs`, because a request with `enable_thinking: true` turns thinking back on even with the server flag set (verified).

## Why

Qwen3.5 thinks by default. A one-line arithmetic question produced 93 thinking tokens before a 1-token answer. At the 8 tok/s baseline, typical thinking (100 to 500 tokens) delays the first visible word by 12 to 60 s, which breaks the "first answer in under 60 s" goal. Answers in Prep Stick are grounded in library passages through tool calls, so long private reasoning matters less. Thinking on, with the reasoning shown collapsed, lost on time to first word.

## Follow-up

Compare answer quality with thinking on and off in the Phase 3 safety eval. If thinking wins on safety, revisit with a `--reasoning-budget`.
