# Phone pairing codes and device tokens

- Date: 2026-11-14
- Status: accepted

## Decision

**Pairing code.** With phone access on, the computer's Settings page shows a 6-digit code and a QR code of `http://<lan ip>:<port>/#/pair?code=<code>`. The code is in the URL fragment, so the phone never sends it in a request line, a log, or a `Referer`; the page reads it and fills the box, and the user taps Pair. The code:

- comes from the OS-seeded CSPRNG (`rand`), uniform over 000000 to 999999;
- lasts 5 minutes and works once; a new code replaces the old one;
- is compared in constant time;
- dies after 5 wrong tries (the computer then shows "Make a new code"), so a guesser on the Wi-Fi gets at most 5 in a million per code the owner makes;
- also sits behind a limit of 10 pairing tries a minute from all clients together (`429 too_many_attempts`), so a script cannot flood the endpoint.

**Device token.** A correct code returns a new device: 32 random bytes as hex, set as cookie `prepstick_device=<token>; HttpOnly; SameSite=Strict; Path=/; Max-Age=34560000` (400 days, the browser cap). The server keeps only the SHA-256 of the token in `data/devices.json` (written to a temp file then renamed), with an id, a name (typed on the phone, or guessed from the User-Agent: "iPhone", "Android phone", "iPad", "Phone"), `created_at` and `last_seen`. Each request hashes the cookie and compares it against every stored hash in constant time. SHA-256 without a salt or slow hash is enough here because the token has 256 bits of entropy; a slow hash only helps for guessable secrets.

- A device unused for 30 days is dropped.
- `last_seen` is written at most once an hour per device, to keep stick writes small.
- At most 10 paired devices.
- Revoking a device (Settings on the computer) removes it from memory and disk. Its next request gets `401 pair_required`, and any response it is still receiving (a chat answer stream, a map file) is cut off at once.
- Turning phone access off stops the listener and cuts every phone response the same way. Paired devices are kept, so a phone does not need a new code the next time phone access is turned on, on the same address and port.

The loopback session token is never accepted on the LAN listener, and the device cookie is never accepted on the loopback listener.

## Why

A 6-digit code is easy to read off a screen and type on a phone. It is weak on its own, so the strength comes from the short life, single use, and the 5-try limit, not from the digits.

Hashing at rest means a copy of the stick does not give anyone a working phone token. Constant-time compare and a fresh random token per device follow the existing session token design (`auth::ct_eq`).

The fragment carries the code so scanning the QR code is the whole flow for most people, while the typed path still works when the camera app opens the link in a different browser.

Alternatives that lost:

- QR code only, no typed code. Some phones cannot scan, or open the link in an app with no cookie jar shared with the browser.
- Approve each phone on the computer instead of a code. It needs the person at the computer to watch for a prompt, and it still needs something to tell two phones apart.
- Per-IP rate limits. IPs on a LAN are cheap to change; the per-code try limit does not depend on them.
- Expire paired devices at the end of each session. Re-pairing every launch is friction without much gain once the mode itself is off by default.
