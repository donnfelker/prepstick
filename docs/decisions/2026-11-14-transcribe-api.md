# `POST /api/transcribe`: audio turned into 16 kHz WAV on the server, in memory, then text

- Date: 2026-11-14
- Status: accepted

## Decision

`POST /api/transcribe` (multipart field `audio`) returns `{ "text", "seconds" }` for the composer (`docs/api.md` "Voice input"). The server, not whisper-server, reads the upload:

- Container sniffed by its first bytes: WAV, MP4/M4A, MP3, FLAC, Ogg. WebM (what Chrome's MediaRecorder makes) is refused with its own message; the UI converts recordings to WAV in the browser first (see `2026-11-14-voice-input-ui.md`).
- Decoded with symphonia 0.6.1 (pure Rust, MPL-2.0, already allowed in `deny.toml` for file-level copyleft), features `wav pcm isomp4 aac mp3 flac ogg vorbis` only. No Opus decoder: none of the pure Rust ones is established yet, and the browser conversion makes it unneeded.
- Mixed to mono, resampled to 16 kHz with our own windowed-sinc resampler (Blackman window, 16 zero crossings, cutoff at 95% of the lower Nyquist frequency; about 40 lines, tested for pass band level and for no folding of a 12 kHz tone), written as 16-bit PCM WAV, then sent to the speech engine through `SpeechService`.
- Limits: 25 MB upload, 2 minutes (decoding stops at 2 minutes 0.5 s), 0.3 s minimum. Silence check before the engine: loudest 30 ms RMS under 0.005 (about -46 dBFS) is `422 no_speech`, because Whisper invents words ("Thank you.") for silence. Text that is only bracketed tags (`[BLANK_AUDIO]`) or one parenthesized sound note also counts as no speech.
- Nothing is stored: the upload, the decoded samples and the WAV live in memory for the request only; no temp files (checked by a test that lists the data folder before and after). The log line has upload size, length, time and word count, never words (checked with grep on the real logs after the 20-question run). whisper-server does not log transcripts (`2026-11-14-speech-sidecar-lockdown.md`).
- Phones may call it: `auth::lan_allowed` allows `POST /api/transcribe` (and nothing else under that path), so a paired phone can dictate with its file input (`<input type="file" accept="audio/*" capture>`, which needs no secure context). Listed in the `docs/api.md` phone table.
- Locked stick: `423 locked`, like chats, since the text goes into a chat.

## Why

- Converting on the server keeps whisper-server's own decoder (miniaudio, C) away from uploads: it only parses WAV files we wrote. It also means `--convert` (ffmpeg through a shell) is never needed.
- Phone voice recorder apps save M4A (AAC) on Android and iPhone; Safari's MediaRecorder makes MP4/AAC. symphonia reads those. A test sends the 22.05 kHz AAC test clips and checks the engine got 16 kHz mono WAV of the right length; through the whole app the 20 AAC clips scored 5.0% WER against 4.0% for the 16 kHz WAVs (one more question wrong, v06; 64 kbit/s AAC of a 22 kHz voice loses a little), see `evals/voice/` (B6).
- Alternatives that lost: ffmpeg on the stick (large, LGPL/GPL builds, a process per request); the browser alone converting (a phone's file input can hand over formats the browser cannot decode); a C Opus library (no C code in the app server).
