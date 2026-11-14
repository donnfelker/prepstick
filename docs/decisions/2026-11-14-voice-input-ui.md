# Voice input UI: microphone button, live recording on the computer, file input on phones

- Date: 2026-11-14
- Status: accepted

## Decision

The composer shows a microphone button when `status.speech.available` is true (`ui/src/components/Composer.svelte`, `ui/src/lib/voice.ts`).

- On the computer (`http://127.0.0.1`, a secure context): the first press asks for the microphone and records with `MediaRecorder` (mono, echo cancellation and noise suppression on). The button turns into a stop button, a line shows "Listening 0:05 of 2:00" with a Cancel button, and Esc in the text box cancels. Recording stops on its own at 2 minutes. A denied or missing microphone gets a plain message.
- On a phone over Wi-Fi (`http://<LAN IP>`, not a secure context, so no microphone API): the same button opens a hidden `<input type="file" accept="audio/*" capture>`, which hands the phone's own voice recorder file back to the page.
- Either way the browser turns the recording into 16 kHz mono 16-bit WAV (`decodeAudioData`, then an `OfflineAudioContext` at 16 kHz, one channel) before upload. Chrome records WebM/Opus, which the server cannot decode; when the browser cannot decode a file, it is sent as it is and the server reads the common formats (`2026-11-14-transcribe-api.md`).
- While the server works, "Turning speech into text..." shows. The text is added to whatever is already in the composer (one space between), the cursor goes to the end, and nothing is sent: the user reads it, fixes it, and presses Send. Send is disabled while recording or transcribing.
- On screens 520 px wide and less, the text box gets its own row above the photo, camera and microphone buttons.

## Why

- Never auto-send: a misheard word ("hyperthermia" for "hypothermia") changes the answer, and the user is the only check.
- Browser conversion keeps uploads small (32 KB per second) and avoids an Opus decoder on the server.
- The file input is the only way to get audio from a phone on plain HTTP (see the plan's "Constraints that shape the design").

Checked in Chrome against the real app (launcher, whisper-server base.en on Metal): on `127.0.0.1` a test clip fed in as the microphone stream was recorded as WebM by `MediaRecorder`, converted to a 109 KB WAV, and "What are the symptoms of carbon monoxide poisoning?" landed in the composer with no chat created; over the LAN listener (paired, 390 px phone viewport, `isSecureContext` false, no `navigator.mediaDevices`) the file input took a 22 kHz AAC `.m4a` and "How do I shut off the water main after a flood?" landed in the composer. A real microphone and a real phone recorder app were not used here (`docs/needs-donn.md`).
