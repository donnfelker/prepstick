# Engine: llama.cpp `llama-server`

Pinned build: **b12110** (commit `cd959bae9`, ggml 0.29.0), the build behind the stable release `v0.9.0` (2026-11-04). The pin lives in `scripts/engine-version.txt`. Record: `docs/decisions/2026-11-05-llama-cpp-pin-b12110.md`.

Everything below was checked by running the macOS arm64 build of b12110 on an M3 Max with `Qwen3.5-4B-Q4_K_M.gguf`, unless a line says otherwise. Flags change between builds: rerun these checks when the pin moves.

## Command line the launcher should use

```
LLAMA_API_KEY=<random per-session token>   (environment, not argv)

llama-server
  --host 127.0.0.1
  --port <free port picked by the launcher>
  --model <stick>/models/<file from manifest>
  --alias <manifest id>                      e.g. qwen3.5-4b-q4_k_m
  --ctx-size <manifest context_length>       16384 for Qwen3.5 4B
  --parallel 1
  --jinja
  --reasoning off
  --no-ui
  --offline
  --cors-origins localhost
  --cache-ram 0                              Standard tier; see below
  --log-colors off
  --temp 0.7 --top-p 0.8 --top-k 20 --min-p 0 --presence-penalty 1.5
```

Add nothing for GPU offload (see "GPU layers"). On CPU-only engine builds there is no GPU device to pick, so the same command works.

| Flag | Why | Verified |
|---|---|---|
| `--host 127.0.0.1` | Loopback only. This is also the build default, but pass it so a future default change cannot expose the engine. | Log: `listening on http://127.0.0.1:<port>` |
| `--port N` | Default is 9931. The launcher picks a free port (bind port 0, read it, close, pass it). There is a small race. If the port is taken the server logs `couldn't bind HTTP server socket` and exits with code 1, but only after loading the model (3.7 s here), so retry with a new port. | Yes |
| `--model PATH` | Absolute path to the GGUF on the stick. | Yes |
| `--alias ID` | Name returned by `/v1/models` and echoed in `model` fields. Use the manifest id. | `/v1/models` showed `qwen3.5-4b-q4_k_m` |
| `--ctx-size N` | Default 0 means "use the model's training context" (262,144 for Qwen3.5), which would try to reserve about 8 GiB of KV. Always pass the manifest value. | See memory table |
| `--parallel 1` | One user, one slot. The default (`-1`, auto) can create several slots and multiply KV memory. | Log: `n_slots = 1` |
| `--jinja` | Uses the GGUF's own chat template, needed for tool calling. Already the default in this build (`--jinja, --no-jinja ... default: enabled`); pass it anyway so the intent is explicit. | `/props` shows `supports_tool_calls: true` |
| `--reasoning off` | Qwen3.5 thinks by default. Off skips the thinking block (see "Reasoning"). | Yes |
| `--no-ui` | Turns off the built-in web UI. `--no-webui` still works but the log calls it deprecated. With it off, `GET /` returns 404. | Log: `The UI is disabled`; `GET /` → 404 |
| `--offline` | "forces use of cache, prevents network access" for the model download flags. We never pass `-hf`/`-mu`, so this is belt and braces. | Accepted |
| `--cors-origins localhost` | The default is `*` and the server warns at startup (`security: no API key is set and CORS allows all origins`). With `localhost`, a preflight from another origin is refused. | Log: `(CORS) skip non-localhost origin: http://evil.example` |
| `LLAMA_API_KEY` env | Requires `Authorization: Bearer <key>` on every API route, so other local processes and web pages cannot use the engine. Pass it in the environment, not argv, so it does not show in `ps`. `--api-key-file` also works. | `/v1/models`, `/props`, `/slots` → 401 without it; `/health` stays open |
| `--cache-ram 0` | The default host-RAM prompt cache is up to 8192 MiB. That is too much on an 8 GB laptop. `0` disables it (log: `--cache-idle-slots requires --cache-ram, disabling`). The single slot still reuses its own KV for the follow-up turn of the same chat. On the Large tier a value like 2048 is reasonable; not measured yet. | Yes |
| `--log-colors off` | Plain logs when the launcher captures stderr to `data/logs/`. (`auto` already turns colors off when stderr is not a terminal.) | Accepted, server ran |
| sampling flags | Qwen's model card values for non-thinking ("instruct") mode. Server-level defaults; a request body can still override them. | `/props` → `temperature 0.7, top_k 20, top_p 0.8, min_p 0, presence_penalty 1.5` |

Flags that no longer exist in b12110: `--no-mmap` and `--mlock` (both fail with `error: invalid argument`). Use `--load-mode` instead.

Do not pass: `--tools`, `--agent`, `--mcp-servers-*`, `--ui-mcp-proxy`, `--connect` (peer-to-peer tunnel), `-hf`/`-mu`/`-dr` (downloads), any `--*-default` preset (those download weights).

## Health endpoint

`GET /health`, no API key needed.

| Phase | Status | Body |
|---|---|---|
| Process started, socket not open yet | connection refused | none |
| Model loading | `503` | `{"error":{"message":"Loading model","type":"unavailable_error","code":503}}` |
| Ready | `200` | `{"status":"ok"}` |

Measured: the socket opens about 0.12 s after spawn, then 503 until ready. Poll every 100 to 250 ms. The server prints `server_on_li: listening on http://127.0.0.1:<port>` and `model loaded` to stderr when ready; health polling is the reliable signal. The 503 body has no progress number, so the launcher's loading progress has to come from elapsed time against an estimate (file size divided by measured read speed) or from parsing log lines.

On a load failure the process exits with code 1. Checked: a truncated GGUF (`gguf_init_from_reader: failed to read key-value pairs`), a missing file, and a busy port. Treat any exit before 200 as `EngineState::Failed`. Out of memory was not tested.

## Chat completions

`POST /v1/chat/completions`, OpenAI format, `Authorization: Bearer <key>`.

### Streaming

`"stream": true` gives Server-Sent Events. Each event is one line `data: <json>` and a blank line. The stream ends with `data: [DONE]`.

1. First chunk: `{"choices":[{"index":0,"delta":{"role":"assistant","content":null},"finish_reason":null}], "id":"chatcmpl-...", "model":"<alias>", "object":"chat.completion.chunk", ...}`
2. Text chunks: `delta.content` with a few characters each.
3. Last chunk: `{"choices":[{"finish_reason":"stop"|"length"|"tool_calls","delta":{}}], ..., "timings":{...}}`. `timings` has `prompt_n`, `prompt_ms`, `prompt_per_second`, `predicted_n`, `predicted_ms`, `predicted_per_second`, `cache_n`.
4. `data: [DONE]`

The server sends an SSE ping every 30 s on idle streams (`--sse-ping-interval`), so the parser must skip lines that do not start with `data: `.

Cancel: closing the HTTP connection stops generation. Log: `stop: cancel task, id_task = N`, and the slot goes idle (`/slots` shows `is_processing: false`).

### Tool calls (streamed)

Send OpenAI `tools` in the request. With `--jinja` and Qwen3.5's template, tool calls come back as OpenAI `delta.tool_calls`, not as text:

```
data: {"choices":[{"delta":{"role":"assistant","content":null}, ...}]}
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"vWHd5J2k...","type":"function","function":{"name":"search_library","arguments":"{"}}]}}]}
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"query\":\""}}]}}]}
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"how"}}]}}]}
...  more argument fragments ...
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"}"}}]}}]}
data: {"choices":[{"finish_reason":"tool_calls","delta":{}}], "timings":{...}}
data: [DONE]
```

Rules for the parser:
- The first fragment for a call carries `id`, `type`, and `function.name`. Later fragments carry only `index` and `function.arguments`.
- Concatenate `arguments` per `index`, then parse as JSON once `finish_reason` is `tool_calls`.
- `/props` reports `supports_parallel_tool_calls: true`, so several indexes can appear in one turn.

To continue, append the assistant message with `tool_calls` and one `{"role":"tool","tool_call_id":"<id>","content":"<result>"}` per call, then send again. Verified: Qwen3.5 4B answered from the tool result ("rolling boil for 1 minute ... above 6,500 feet ... 3 minutes").

## Reasoning (Qwen3.5 thinking)

Qwen3.5 models think by default and do not support the `/think` and `/nothink` soft switches (model card).

| Setting | Result (verified) |
|---|---|
| default (`--reasoning auto`, `--reasoning-format auto`) | Thinking goes to `message.reasoning_content` (streamed as `delta.reasoning_content`); `content` holds only the answer. A one-line arithmetic question produced 93 tokens of thinking for a 1-token answer. |
| `--reasoning off` on the server | No thinking; `content` is the answer. |
| request `"chat_template_kwargs":{"enable_thinking":false}` | Same as off, per request. |
| request `"chat_template_kwargs":{"enable_thinking":true}` with server `--reasoning off` | Thinking comes back. **A request can override the server flag**, so the app server must not forward client-supplied `chat_template_kwargs`. |
| request `"reasoning_format":"none"` | Thinking appears inline in `content` inside `<think>...</think>`. Avoid. |

Recommendation: `--reasoning off`. On the 8 tok/s baseline, 100 to 500 thinking tokens is 12 to 60 s before the first visible word. Record: `docs/decisions/2026-11-05-qwen-thinking-off.md`. If thinking is ever turned on, the app server should drop `delta.reasoning_content` or show it collapsed, never mix it into `delta` text.

## GPU layers and devices

- `--gpu-layers` defaults to `auto`, and `--fit on` (default) fits unset options into device memory with a 1024 MiB margin. On Metal the log shows `offloaded 33/33 layers to GPU`. Leave both at their defaults for GPU builds.
- `--device none` keeps everything on the CPU. `--gpu-layers 0` alone does not on Metal: on an M3 Max it was slower than `--device none` (7 vs 20 tok/s in one run, under heavy machine load), so use `--device none` if the launcher ever needs a forced CPU fallback on a GPU build.
- `--list-devices` prints `MTL0: Apple M3 Max (110100 MiB, 110100 MiB free)`; the launcher can use it to confirm a GPU build sees a device before choosing it (for Vulkan and CUDA, not checked yet).

## Model loading and mmap

- `--load-mode` (default `auto` = mmap unless a device cannot) replaces `--no-mmap`/`--mlock`. Values: `auto`, `none`, `mmap`, `mlock`, `mmap+mlock`, `dio`.
- Warm cache, M3 Max internal SSD: `auto` ready in 0.53 s with 3.4 GB RSS; `none` and `dio` ready in about 1.05 s with 4.5 GB RSS (a full copy into RAM).
- With mmap, pages are read from the stick on demand, so a slow stick shows up in the first request as well as at load. The "copy model to this computer" option and the mmap test on the slowest stick are still owed (plan, Phase 1 Measurements).

## Memory (Qwen3.5 4B Q4_K_M, Metal)

From `-lv 4` logs. Qwen3.5 is hybrid: only 8 of 32 layers keep a KV cache, so KV costs 32 KiB per token.

| ctx | KV | recurrent state | compute (GPU + CPU) | model | total |
|---|---|---|---|---|---|
| 8192 | 256 MiB | 50 MiB | 109 + 28 MiB | 3,101 MiB | about 3.5 GiB |
| 16384 | 512 MiB | 50 MiB | 149 + 36 MiB | 3,101 MiB | about 3.8 GiB |
| 32768 | 1024 MiB | 50 MiB | 229 + 52 MiB | 3,101 MiB | about 4.4 GiB |

16384 fits an 8 GB laptop with room for the OS and browser. Qwen's card advises 128K+ for long thinking; that does not apply with thinking off.

## Other endpoints

- `GET /v1/models`: alias, `n_ctx`, `n_ctx_train`, `n_params`, size. Needs the key.
- `GET /props`: chat template capabilities, default sampling, build info (`b12110-cd959bae9`). Needs the key.
- `GET /slots`: per-slot state (`is_processing`). Needs the key. `--no-slots` hides it.
- `/metrics` is off unless `--metrics`.

## What the release archives contain (b12110)

From the release asset list and the archive listings. All archives are flat (no subfolders).

| Archive | Size | Contents |
|---|---|---|
| `llama-b12110-bin-macos-arm64.tar.gz` | 16.7 MB | `llama-server`, `llama-bench`, other tools, `libllama*`, `libggml-{base,cpu,blas,metal,rpc}` dylibs as `X.0.29.0.dylib` plus symlinks, `LICENSE` (MIT) |
| `llama-b12110-bin-macos-x64.tar.gz` | 12.4 MB | Same set for Intel. No Metal dylib (CPU + BLAS + RPC only). |
| `llama-b12110-bin-win-cpu-x64.zip` | 24.7 MB | `llama-server.exe` (9.7 KB stub) + `llama-server-impl.dll`, `llama.dll`, `llama-common.dll`, `mtmd.dll`, `ggml.dll`, `ggml-base.dll`, `ggml-rpc.dll`, `libomp.dll` (+ `LICENSE-LLVM-OpenMP`), and **14 CPU variants**: `ggml-cpu-{x64,sse42,sandybridge,ivybridge,piledriver,haswell,skylakex,cannonlake,cascadelake,cooperlake,icelake,alderlake,sapphirerapids,zen4}.dll` |
| `llama-b12110-bin-win-vulkan-x64.zip` | 37.7 MB | Everything in the CPU zip plus `ggml-vulkan.dll` (42 MB). Needs the GPU vendor's Vulkan driver on the host. |
| `llama-b12110-bin-win-cuda-12.4-x64.zip` / `-13.4-x64.zip` | 287 / 169 MB | CUDA build; the CUDA runtime DLLs ship separately in `cudart-llama-bin-win-cuda-*-x64.zip` (391 / 424 MB) |
| `llama-b12110-bin-ubuntu-x64.tar.gz` | 23.1 MB | Linux equivalent: `llama-server`, `libllama*.so`, `libggml*.so`, the same **14 `libggml-cpu-*.so` variants** |
| `llama-b12110-bin-ubuntu-vulkan-x64.tar.gz` | 35.9 MB | CPU set plus `libggml-vulkan.so` (41 MB) |
| `llama-b12110-bin-ubuntu-cuda-12.8-x64.tar.gz` | 187 MB | plus `cudart-...` 594 MB |
| others | | ROCm, SYCL, OpenVINO, arm64, s390x, Android, xcframework |

**CPU backends load dynamically on Windows and Linux.** One CPU build carries every `ggml-cpu-<microarch>` variant and ggml picks the best one for the host at startup (built with backend dynamic loading). So "CPU-AVX2" and "CPU-baseline" do not need separate engine folders: one `engine-cpu/` covers a 2012 Sandy Bridge and a 2023 Zen 4. The Vulkan folder also contains the CPU variants, so it can fall back to CPU for ops the GPU lacks. Not run on Windows or Linux yet: confirm on the test machines that the right variant loads (log line names the CPU backend). Proposed record: `docs/decisions/2026-11-05-single-cpu-engine-folder.md`.

### Copying engine files onto exFAT

exFAT has no symlinks. The macOS and Linux archives use `libfoo.dylib -> libfoo.0.dylib -> libfoo.0.29.0.dylib` chains. Binaries load the `.0` names through `@rpath`/`RUNPATH` (`@loader_path` on macOS), so copy each needed library as a real file under its `.0` name and skip the other links. For macOS `llama-server` + `llama-bench` the full set is:

```
llama-server llama-bench LICENSE
libggml-base.0.dylib libggml-blas.0.dylib libggml-cpu.0.dylib libggml-metal.0.dylib
libggml-rpc.0.dylib libggml.0.dylib libllama.0.dylib libllama-common.0.dylib
libllama-server-impl.dylib libllama-bench-impl.dylib libmtmd.0.dylib
```

That is 30 MB. `scripts/fetch-engine.sh` does this per platform. Record: `docs/decisions/2026-11-05-engine-files-no-symlinks.md`.

The macOS `llama-server` links `/usr/lib/librdma.dylib` weakly; it runs without it.

## Re-checking after a re-pin

1. `scripts/fetch-engine.sh` with the new tag.
2. `llama-server --help` and diff against this file's flag table.
3. `scripts/spike/bench.sh dev-stick`.
4. One streamed request with `tools` and confirm the `delta.tool_calls` shape above.
