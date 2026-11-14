# Speech engine builds per platform, and how whisper-server is locked down

- Date: 2026-11-14
- Status: accepted

## Decision

`scripts/fetch-speech.sh` puts whisper.cpp `whisper-server` (pin `scripts/speech-version.txt`, `b5454`; archive SHA-256 in `scripts/speech-assets.sha256`) in `bin/<platform>/engine-speech/`, beside the llama.cpp `engine-*` folders, so the existing Linux copy step, Windows runtime copy, and checksums pick it up.

| Platform | Build | Source | Size on the stick | Checked here |
|---|---|---|---|---|
| macOS (arm64 + x86_64) | Built from the pinned source tarball: static (`BUILD_SHARED_LIBS=OFF`), Metal with the shader library embedded, `GGML_NATIVE=OFF`, macOS 13.3 and later, one universal file. Lives in `Prep Stick.app/Contents/MacOS/engine-speech/` (`make-app.sh --speech`). | `whisper.cpp-b5454.tar.gz` (9,626,957 bytes) | 16 MB | Yes: arm64 on Metal and CPU, x86_64 under Rosetta 2 (all of `2026-11-14-speech-engine.md`) |
| Windows x64 | Official release zip `whisper-bin-x64.zip` (CPU; ggml picks a `ggml-cpu-<microarch>.dll` at start). Only `whisper-server.exe`, `whisper.dll`, `ggml*.dll` are kept. Needs `MSVCP140.dll`, `VCRUNTIME140.dll`, `VCRUNTIME140_1.dll` (already copied for the engine) and `VCOMP140.DLL` (OpenMP), which `scripts/fetch-vcruntime.sh` now takes from the same Microsoft VC 14.44 redist package (`Microsoft.VC143.OpenMP\vcomp140.dll`, SHA-256 `55aba23c...677164`). | 8,928,640 bytes | 11 MB + 0.2 MB | No: imports read with `objdump -p`; not run (no Windows machine here) |
| Linux x86_64 | Official release tarball `whisper-bin-ubuntu-x64.tar.gz` (CPU, same runtime CPU pick). `whisper-server`, `libwhisper.so.1`, `libggml*.so*`; RUNPATH `$ORIGIN`. Needs glibc 2.34 or later and `libgomp.so.1`, copied in with `--libgomp` like the engine (`2026-11-05-linux-engine-libgomp.md`). | 10,364,195 bytes | 20 MB | Yes, as amd64 in Docker on this Mac: Ubuntu 22.04 transcribed a test clip; minimal Debian 12 (`debian:12-slim`, no libgomp installed) started and answered with the copied libgomp |

No GPU speech build on Windows or Linux: the official CUDA zips are 285 to 685 MB and base.en already takes about 0.2 to 0.8 s per question on a CPU. ARM Windows and ARM Linux are not covered, the same as the chat engine.

How whisper-server runs (`crates/launcher/src/speech.rs`, `build_speech_args`):

- `--host 127.0.0.1` and a free port picked by the launcher, like llama-server.
- whisper-server has no API key option, and it sends `Access-Control-Allow-Origin: *` on every response, so any web page in the browser could post audio to it, or call its `/load` route, which loads any file path as a model and exits the process when the file is not a model. So every route sits under a random prefix: `--request-path /<32 hex characters>` from the OS random generator, new at each start. Without the prefix every route is `404` (checked: `/health` and `/` gave 404, `/<secret>/health` gave 200). Only the launcher knows the prefix; the browser and phones talk to our app server (`POST /api/transcribe`), never to whisper-server.
- The prefix is in the command line (whisper-server reads it only from argv), so another program running as the same user could read it from the process list. Such a program can already read the stick. It is a different secret from the session token.
- `--public <engine folder>/no-static-files`: the default serves files from `examples/server/public` under the current folder; a folder that does not exist turns that off.
- Never `--convert`: it runs `ffmpeg` through `system()` and writes temp files. The app server turns every upload into 16 kHz mono 16-bit WAV in Rust first (`2026-11-14-transcribe-api.md`), so whisper-server only ever parses WAV we wrote.
- `--language en --no-timestamps --suppress-nst`, `--threads` at most 4, `--no-gpu` everywhere except Apple Silicon.
- whisper-server prints request file names and timing to its log, not the transcript (`print_realtime` is off by default); the launcher's log for it is `data/logs/speech-engine.log`.

## Why

- Release binaries exist for Windows and Linux and match the pinned source tag, so they need no build machine. macOS has no release binary (only an iOS/macOS xcframework), so it is built here. A static single file avoids dylib paths and signing many files, and the universal binary covers Intel Macs, like the launcher.
- Putting the folder under the `engine-` name reuses `start-linux.sh`'s copy to `~/.cache/prepstick/` (stick mounts are often `noexec`), make-stick's Linux libgomp check, and the Windows runtime copy loop, without new code paths.
- Alternatives that lost: an API key patch to whisper-server (a fork to maintain); proxying through a Unix socket (not on Windows); `whisper-cli` per request (loads the 148 MB model for every question, about 0.3 s more, and a new process each time).

## Follow-up

- Run the Windows build on a clean Windows 10 or 11 machine with only the app-local runtime DLLs (`docs/needs-donn.md`).
- Rebuild and re-measure when the pin moves; flags change between whisper.cpp builds.
