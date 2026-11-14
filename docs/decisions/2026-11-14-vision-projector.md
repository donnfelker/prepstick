# Vision: Qwen3.5 projector files (mmproj F16) beside each chat model

- Date: 2026-11-14
- Status: accepted

## Decision

Photos are read by the chat model itself, through llama.cpp's multimodal projector (`--mmproj`). Each chat model in `models/manifest.json` can name its projector file; no separate vision model runs.

| Chat model | Projector file on the stick | Source | Size (bytes) | SHA-256 | License |
|---|---|---|---|---|---|
| Qwen3.5 4B Q4_K_M | `mmproj-Qwen3.5-4B-F16.gguf` | `https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/mmproj-F16.gguf` | 672,423,616 | `cd88edcf8d031894960bb0c9c5b9b7e1fea6ebee02b9f7ce925a00d12891f864` | Apache-2.0 |
| Qwen3.5 9B Q4_K_M | `mmproj-Qwen3.5-9B-F16.gguf` | `https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/resolve/main/mmproj-F16.gguf` | 918,166,080 | `f70dc3509053962b0d0d3ee8a7eacebf5d60aa560cad78254ae8698516ae029f` | Apache-2.0 |

- The files are renamed on the stick (both are `mmproj-F16.gguf` upstream). The SHA-256 values match the Hugging Face LFS ids, and the chat GGUFs on the dev stick match the same unsloth repos, so each projector is the one built for its model.
- License: Apache 2.0, the same as the Qwen3.5 weights (`licenses/Qwen3.5-LICENSE.txt` already covers them; the repos' card data says `apache-2.0`, base models `Qwen/Qwen3.5-4B` and `Qwen/Qwen3.5-9B`).
- F16, not BF16 (3 MB larger, slower on CPUs without BF16) or F32 (twice the size, no gain for reading labels).
- Photos are resized by the server so the longest side is at most 1024 pixels before they reach the engine (decided in A3). The engine keeps the model's own image token limits.

## Why

Measured on the dev machine (Apple M3 Max, 128 GB) with the stick's llama.cpp b12110 Metal build, `--ctx-size 16384`, one request reading the FDA 2016 Nutrition Facts label (public domain, 533 x 1024 JPEG, 572 prompt tokens with the image, about 545 of them for the image), 200 output tokens, temperature 0. "CPU" is `--device none --threads 4 --threads-batch 4`, the stand-in for the 8 GB baseline laptop (four cores, no usable GPU). Footprint is macOS `footprint` (memory the process really holds; RSS also counts mapped model pages the OS can drop).

| Run | Footprint idle | Footprint after one photo | RSS after | Image prompt time | Request wall time | Output speed |
|---|---|---|---|---|---|---|
| 4B CPU, no projector (today) | 3,279 MB | 3,345 MB | 6,021 MB | 0.3 s (text only) | 1.6 s | 32 tok/s |
| 4B CPU + projector | 3,974 MB | 4,263 MB | 6,811 MB | 11.6 s | 18.2 s | 31 tok/s |
| 4B CPU + projector, `--image-max-tokens 256` | 3,932 MB | 4,072 MB | 6,749 MB | 4.9 s | 11.3 s | 31 tok/s |
| 4B Metal + projector | 1,576 MB | 1,731 MB | 4,132 MB | 0.9 s | 3.3 s | 86 tok/s |
| 9B CPU + projector | 6,489 MB | 6,824 MB | 11,292 MB | 18.3 s | 29.3 s | 18 tok/s |
| 9B Metal + projector | 1,815 MB | 1,885 MB | 7,189 MB | 1.3 s | 4.9 s | 55 tok/s |

- RAM: the 4B projector adds about 0.7 GB held at idle and 0.9 GB after the first photo (compute buffers). The 4B model then holds about 4.3 GB on the CPU, which fits on an 8 GB laptop next to the OS and a browser, with less headroom than before. The 9B projector is Large tier only (16 GB and up), where 6.8 GB fits.
- Speed: one photo costs about 12 s of prompt time on four fast cores; a slower baseline laptop will likely take two to three times that. On a GPU it is about a second. The 256-token cap halved CPU time and still read this clean label perfectly, but small print on real photos needs more tokens, so the cap is not set now (see Follow-up).
- Accuracy: both models transcribed every line of the label exactly in every run above.
- Alternatives that lost: a separate small vision model (for example a 2B VL model) would add a second engine and a second model's RAM; the Qwen3.5 projector reuses the chat model already in memory. A cloud OCR service is ruled out (no network).

## Follow-up

- Measure the image prompt time on the real 8 GB baseline laptop. If it is over about 30 s, pass `--image-max-tokens 512` (or lower) on CPU-only engines and record it.
- The A8 vision eval decides whether the 4B is good enough at photos of plants and wounds to keep the nature mode on for the Standard tier.
