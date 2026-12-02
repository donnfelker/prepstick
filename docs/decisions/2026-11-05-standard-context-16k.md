# Standard tier context is 16,384 tokens

- Date: 2026-11-05
- Status: accepted

## Decision

`context_length` for Qwen3.5 4B in `models/manifest.json` is 16384. The launcher passes it as `--ctx-size`.

## Why

Measured on Metal: Qwen3.5 4B keeps a KV cache in only 8 of its 32 layers, so KV costs 32 KiB per token. At 16K the engine uses about 3.8 GiB in total (512 MiB KV), which leaves room for the OS and a browser on an 8 GB laptop. 8K (about 3.5 GiB) would leave too little room for several library passages plus tool-call turns. 32K (about 4.4 GiB) is tight on 8 GB once Windows and a browser are running. Leaving it at the model default (262,144) would try to reserve about 8 GiB of KV.

## Follow-up

Re-check peak memory on the 8 GB baseline laptop with a long tool-calling chat.
