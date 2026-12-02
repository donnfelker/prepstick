# Voice input: whisper.cpp `whisper-server` with `ggml-base.en`

- Date: 2026-11-14
- Status: accepted

## Decision

Speech to text runs in a second sidecar, whisper.cpp's `whisper-server`, with the English-only base model. It runs on this computer only, on loopback, started on first use (see `2026-11-14-speech-sidecar-lockdown.md` and `2026-11-14-speech-on-demand.md`).

| Part | Version | Source | Size (bytes) | SHA-256 | License |
|---|---|---|---|---|---|
| whisper.cpp source | tag `b5454` (release `v1.9.5`, 2026-10-06, ggml 0.26.0) | `https://github.com/ggml-org/whisper.cpp/archive/refs/tags/b5454.tar.gz` | 9,626,957 | `9aa617f410d9c7f0dae952eb2b77eafdcfb310c2d622cca1f83633fd89a213bc` | MIT |
| Model `ggml-base.en.bin` (on the stick) | OpenAI Whisper base.en, ggml format | `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin` | 147,964,211 | `a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002` | MIT |
| Model `ggml-small.en.bin` (measured, not shipped) | OpenAI Whisper small.en | `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en.bin` | 487,614,201 | `c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d` | MIT |

- License: whisper.cpp is MIT (`LICENSE`, "Copyright (c) 2023-2026 The ggml authors"). OpenAI released the Whisper code and model weights under MIT (`github.com/openai/whisper`, README "License"); the ggml conversions on the `ggerganov/whisper.cpp` Hugging Face repo are tagged `license: mit`. The texts go in `packaging/licenses/` (`whisper.cpp-MIT.txt`, `Whisper-models-MIT.txt`).
- Model: `base.en` (English only, 74M parameters, F16 ggml). The quantized `base.en-q5_1` (57 MB) was not tested; the 148 MB file is small next to the chat model.
- Requests use temperature 0, language `en`, no initial prompt (see Why).

## Why

Measured with `evals/voice/bench.py engine` on the dev machine (Apple M3 Max) with the 20 spoken test questions of `evals/voice/` (55 s of audio, 200 words; synthetic voices from macOS `say` in US, UK, Australian, Irish, Indian and South African English). whisper-server built from the pinned source (macOS universal, Metal; see the lockdown record). "CPU N" is `--no-gpu --threads N`; "x86 Rosetta" is the x86_64 slice of the same binary under Rosetta 2, the slowest setting available here and the closest stand-in for the 8 GB baseline laptop. Latency is one request (upload to text) for a 2 to 4 s question. RSS is the process resident size after load and its peak over the 20 requests. Results in `evals/voice/results/2026-11-14-engine-*.json`.

| Model | Setting | WER | Questions with an error | Latency median (max) | Real-time factor | RSS idle / peak |
|---|---|---|---|---|---|---|
| base.en | CPU 4 | 4.0% | 3 of 20 | 0.19 s (0.20) | 0.068 | 258 / 320 MB |
| base.en | CPU 2 | 4.0% | 3 of 20 | 0.31 s (0.32) | 0.113 | 260 / 321 MB |
| base.en | x86 Rosetta, CPU 4 | 4.0% | 3 of 20 | 0.78 s (0.80) | 0.280 | 292 / 368 MB |
| base.en | Metal | 4.0% | 3 of 20 | 0.05 s (0.76, first request) | 0.030 | 314 / 327 MB |
| small.en | CPU 4 | 3.0% | 3 of 20 | 0.57 s (0.58) | 0.206 | 632 / 723 MB |
| small.en | CPU 2 | 3.0% | 3 of 20 | 0.94 s (0.98) | 0.340 | 634 / 727 MB |
| small.en | x86 Rosetta, CPU 4 | 3.0% | 3 of 20 | 2.47 s (2.84) | 0.908 | 646 / 763 MB |
| small.en | Metal | 3.0% | 3 of 20 | 0.09 s (0.31) | 0.038 | 714 / 739 MB |

- Accuracy is close: both models got 17 of 20 questions word for word. base.en wrote "hyperthermia" for "hypothermia", "2-0 decay" for "tourniquet" (a fast 1.8 s clip), and garbled "Can I drink" on one voice; small.en fixed "hypothermia" but missed "tourniquet", "What should go" and "Can I". Two words of difference on 200.
- Speed and memory decide it. small.en is three times slower on the CPU (about 2.5 s per question on the slow setting against 0.8 s) and holds 2.3 times the memory. On the 8 GB baseline the 4B chat model already holds about 3.3 to 4.3 GB (`2026-11-14-vision-projector.md`); 0.3 GB for speech fits beside it, 0.7 GB is a real cost for two words.
- Whisper encodes a fixed 30 s window, so a short question costs about the same as a 10 s one; the real-time factor above is for short questions and gets better for longer ones.
- The transcript always goes into the composer for the user to check before sending, which makes a small error cheap.
- Initial prompt: a vocabulary hint naming "tourniquets, hypothermia, splints" fixed those words (base.en 2.0% WER) but was written after seeing this set's errors, so the number is not fair. A generic hint ("first aid, medicine, emergencies, or survival") gained one word. Not used for now: prompts can also leak into the text of silent or noisy clips.
- Alternatives that lost:
  - llama.cpp audio models (Ultravox, Qwen2-Audio, Voxtral through `--mmproj`): Qwen3.5 has no audio input, so this needs a second LLM of 3B parameters or more (2 GB and up), far more than whisper's 148 MB, and slower.
  - small.en, medium.en: see above; medium is 1.5 GB.
  - The browser's own speech recognition (Web Speech API): Chrome sends audio to Google's servers. Ruled out (no network).
  - whisper.cpp linked into our Rust binary (whisper-rs): one process less, but it would put the model in the launcher's memory for the whole session and need a C++ and Metal cross-build for every Rust target. The sidecar matches how llama-server already runs and can be stopped to give the memory back.

## Follow-up

- Measure on the real 8 GB baseline laptop (Windows, CPU build) with real voices, not synthetic ones. If WER on real speech is much worse, try small.en on Large tier hosts only, or a vocabulary prompt checked on a held-out set.
