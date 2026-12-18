# Manual tests on real hardware

Checks that need a person, real machines or real phones. Automated tests cover the rest (`cargo test --workspace`, `npm test`). Record results in `docs/spike-results.md` or the pull request, with the machine, OS version and browser.

## Gate 1: speed on the 8 GB baseline laptop

Hardware: a 2020-era Intel i5 laptop, 8 GB RAM, no discrete GPU, Windows 10 or 11, plus an exFAT stick.

1. Build a stick (`docs/packaging.md`) and copy it onto the stick.
2. Replug the stick (cold cache), then in PowerShell: `scripts\spike\bench.ps1 -StickRoot E:\ -Label baseline`.
3. Paste the table row into `docs/spike-results.md`.
4. Pass: load (spawn to `/health` 200) under 30 s, chat 8+ tok/s. Also time plug-in to first answer by hand (goal under 60 s).
5. Repeat on an Apple Silicon Mac, an Intel Mac, a Windows machine with a Vulkan GPU, and Linux (`scripts/spike/bench.sh /media/$USER/PREPSTICK`).
6. Check that the engine log (`data/logs/engine.log`) names the CPU backend it loaded (for example `ggml-cpu-haswell`), and on a pre-AVX2 machine, that a lower variant loads.

## Gate 2: one double-click start on each OS

For each machine below: plug in a stick flashed from a release image, double-click the launcher, wait for Ready, ask one question, get an answer, click Quit. Then move the stick to a second machine and confirm the chat is still there.

| Machine | Launcher | Also check |
|---|---|---|
| Windows 10 22H2 (clean, Defender on) | `Start Prep Stick.exe` | no UAC prompt, no console window; note any SmartScreen or Defender prompt; Task Manager shows `llama-server.exe` exits after Quit |
| Windows 11 (clean) | same | same; also try with the VC++ redistributable uninstalled (Apps, search "Visual C++") |
| Mac, Apple Silicon, latest macOS | `Prep Stick` in Finder | note any Gatekeeper dialog; whether a "removable volume" prompt appears and what it says; the engine log says `metal` |
| Mac, Intel, macOS 13.3 or newer | same | starts on the CPU; note load time and tok/s |
| Ubuntu 22.04 or 24.04 desktop | `start-linux.sh` | GNOME Files may open the script in a text editor: right-click, Run as a Program; if that item is missing, use the terminal line in README.txt |
| Fedora desktop | same | `mount \| grep PREPSTICK` shows whether the stick is noexec; the copy to `~/.cache/prepstick/` happens once |
| Debian 12 desktop | same | same |
| Any Linux, exec mount | `bin/linux-x64/Prep_Stick.AppImage` | starts with a double-click; without FUSE, `--appimage-extract-and-run` works |

## Gate 3: warnings on clean machines

Unsigned builds show the OS warnings by design (`docs/decisions/2026-12-18-unsigned-preview-releases.md`). On a signed build the goal is no warning at all.

1. Fresh Windows 10 and Windows 11 installs (VMs are fine; snapshot before each run), Defender and SmartScreen on, fully updated.
2. Install one third-party antivirus per snapshot, with default settings. Two or three different ones are enough.
3. For each: copy the stick image onto a real stick, plug it in, let the antivirus scan it, double-click `Start Prep Stick.exe`, wait for Ready, ask a question. Also download the Windows bundle in a browser and run it from Downloads (that adds the Mark of the Web, the stricter SmartScreen path).
4. Pass (signed builds): no SmartScreen dialog, no detection, quarantine, or "suspicious behavior" prompt (watch for the antivirus blocking `llama-server.exe` opening a localhost port).
5. On a clean Mac (a new user account is fine): `spctl -a -vv "/Volumes/PREPSTICK/Prep Stick.app"` (signed builds: `accepted, source=Notarized Developer ID`) and `xcrun stapler validate`. Open it with the network off.

## USB drives

On each candidate drive: check real capacity (h2testw on Windows, `f3write` and `f3read` on Linux or Mac), sequential and random read (CrystalDiskMark or `fio`), formatted exFAT. Time a cold model load with the bench scripts and record it in `docs/spike-results.md`.

## Phone access

Once on each OS, with one iPhone and one Android phone on the same Wi-Fi.

1. Start Prep Stick from the stick. Settings, Phone access, tick "Let phones on this Wi-Fi use Prep Stick". The banner should say "Phone access is on at http://<address>:47474/".
2. Firewall prompt: Windows should show "Windows Security Alert" (tick Private only, Allow); macOS "accept incoming network connections?" (Allow). Note the exact wording if it differs from `packaging/README.txt`.
3. iPhone: scan the QR code with the Camera app, open the link in Safari. The code should be filled in; tap Pair. Ask a question, open a library article, open the map and pan around. The "..." menu has no Quit, and Settings says the phone is paired.
4. Android: open the address in Chrome, type the 6-digit code by hand, pair. Ask a question and check the answer streams.
5. Wrong code: on a third browser, type a wrong code 5 times. The computer should say the code stopped working.
6. Remove the Android phone in Settings on the computer while it is streaming an answer. The answer should stop at once and the phone should show the pairing screen on its next request.
7. Home screen: on iPhone, Share, Add to Home Screen, open it; it may ask to pair again (iOS keeps a separate cookie jar for home screen apps). On Android, Chrome menu, Add to Home screen; it opens without a second pairing.
8. Untick phone access. The phones should stop loading. Quit and start Prep Stick again: phone access is off. Turn it on: the paired phones work again without a new code.
9. On a guest or hotel network, note whether it blocks phone to laptop traffic (expected).

## Voice input

1. On each OS: press the microphone in the composer, allow the microphone, say "How do I purify water if I have no filter?", press it again. The text should appear in the box and nothing should be sent. Note how long the first one takes (the speech engine starts then) and the next ones.
2. Deny the microphone once: the message should say how to allow it.
3. Windows: voice input works from the stick on a clean Windows 10 or 11 machine (it needs `VCOMP140.DLL` beside `whisper-server.exe` in `bin/windows-x64/engine-speech/`). If it fails, keep `data/logs/speech-engine.log`.
4. iPhone (paired): tap the microphone and note what iOS offers. Android: tap the microphone; it should open a recorder app, and the text should appear.
5. Say five emergency questions of your own on the 8 GB laptop and note any wrong words.
6. After 5 minutes without voice input, `whisper-server` should have stopped (Task Manager or Activity Monitor).

## Baseline laptop: memory, unlock time, Full Wikipedia

- **Memory.** Start a build made with `--allow-unvetted-vision` from the stick, ask one question, send one photo, use voice input once, then read Task Manager, Details, "Memory (private working set)" for `prepstick.exe`, every `llama-server.exe` and `whisper-server.exe`, plus total RAM in use. Pass: at least 1 GB free and no heavy paging.
- **Passphrase unlock.** With the 4B model loaded: Settings, Passphrase lock, set a passphrase, Lock now, unlock. `data/logs/prepstick.log` has `key derivation took N ms`. Pass: under 2 s.
- **Full Wikipedia.** Build with `scripts/make-stick.sh --include-pack wikipedia-full`, then time five library searches right after the start (cold) and five more (warm), plus one chat answer with sources.

## North America map on a real stick

1. Build the image with the North America pack (`docs/packaging.md`, "Maps on a sold stick"), copy it to an exFAT stick, time the copy, and run `scripts/stick-sums.sh --check` on the stick.
2. On the baseline laptop and on a Mac, open the map and time the first draw.
3. Pan from the whole continent (zoom 4) to a city at zoom 13 and back. Pass: no tiles that stay blank and no stall over a second or two. Note the browser's memory after the pans.
4. Search "hospital" near a town, and right-click "Ask about this spot" in Canada or Mexico; both answer within a second or two.

## Library sources

ATP 4-02.11 (2026) and ATP 3-50.21 (2018) in the Essentials pack came from Internet Archive copies of the PDFs. Download both from armypubs.army.mil, compare them (hash or text diff) with the copies `library-build` downloaded, and replace them if they differ. `docs/library-sources.md` lists the exact files.
