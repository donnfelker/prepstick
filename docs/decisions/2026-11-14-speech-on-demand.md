# Speech engine starts on first use and stops after 5 minutes without use

- Date: 2026-11-14
- Status: accepted

## Decision

The launcher does not start whisper-server at launch. `SpeechManager` (`crates/launcher/src/speech.rs`) starts it on the first transcription, keeps it while it is used, and stops it after 5 minutes (`IDLE_STOP`) with no transcription. The next request starts it again.

- Voice input is offered (`status.speech.available`) only when the manifest lists a `speech` model, the model file is on the stick, and an `engine-speech/` build exists for this computer. These are cheap file checks at launch; nothing else happens until the first use.
- First use: the model is checked against its SHA-256 (once per session, and the hash is cached in `data/verified.json` like the chat model), then the first runnable build is started on loopback with a new port and secret path, and `/health` is polled every 100 ms (60 s limit). On Apple Silicon a failed GPU start is retried once on the CPU.
- One transcription at a time: a second request waits for the first. The idle check runs every 15 s and never stops the engine during a request.
- A crash is noticed on the next request, which starts the engine again. A failed start is reported to that request (`503`, see `2026-11-14-transcribe-api.md`) and `status.speech.engine` shows `failed`; the next request tries again.
- The process follows the chat engine's rules: killed with the launcher (Linux parent-death signal, Windows job object), `data/speech-engine.pid` for cleanup after a killed launcher (`procguard::kill_stale` now also accepts `whisper-server`), output in `data/logs/speech-engine.log` (capped like `engine.log`).
- The trait between the app server and the launcher is `prepstick_common::speech::SpeechService`: the server hands it a 16 kHz WAV and gets text back. The server never sees the engine's port or secret.

## Why

- Memory: whisper-server with base.en holds 0.26 to 0.37 GB (`2026-11-14-speech-engine.md`). On the 8 GB baseline that is worth giving back while nobody is talking, and most sessions never use voice at all.
- Start cost is small: about 0.2 s to load the model from this Mac's SSD in the tests, about 1.5 s more from a USB 3 stick for 148 MB, plus a one-time hash of the model (under a second). That delay happens once per 5-minute stretch of use.
- 5 minutes: long enough that a back-and-forth conversation by voice keeps it running, short enough to free the memory soon after. Not a setting; change the constant if real use shows otherwise.
- Alternatives that lost: start it at launch (always pays the memory); start a new process per request (`whisper-cli` style, pays the load every time); keep it in the launcher process (`2026-11-14-speech-engine.md`).

## Follow-up

- Measure the cold start from a real USB stick on the baseline laptop.
