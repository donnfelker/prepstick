# Passphrase lock: encrypted chats, notes and pins

- Date: 2026-11-14
- Status: accepted

## Decision

An optional passphrase lock, off until the user sets a passphrase in Settings on the computer.

**What is encrypted** (field by field, so SQLite WAL and small writes keep working):

- Chats: the title, each message's text, and the sources and map places saved with each answer (`chats.title`, `messages.content`, `messages.sources`, `messages.places` in `data/prepstick.sqlite`).
- Notes: title and text (`notes.title`, `notes.body`, same database).
- Chat photos: each file in `data/images/<chat id>/` is sealed as one value (bound to `img:<chat id>:<image id>`) while the lock is set; photos stored before are sealed when it is set, and opened back to JPEG when it is removed. Added by `2026-11-14-chat-photos-sealed.md`.
- Map pins: the whole `data/pins.json` (pin names, notes, coordinates, and the "I'm here" spot) as one sealed value. The file then is not JSON (`e1:...`), so any old code that reads it fails with "damaged" instead of reading an empty list and saving over the pins.

**What is not encrypted**, said plainly in Settings next to the lock:

- Uploaded documents: the files in `data/documents/` and their search index `data/documents.sqlite` (FTS5 text and vectors). See "Why" below.
- A photo's size in pixels, its id, and roughly how large the file is.
- Ids, times, roles (`user`/`assistant`), answer status, self-check status, the number of chats, messages and notes, and roughly how long each one is (a sealed value is 40 bytes plus base64 longer than its text).
- Settings (`data/settings.json`), the paired phones list (`data/devices.json`), logs (`data/logs/`), the library and maps.
- Anything on the computer while Prep Stick runs: the browser's memory, the engine's memory, and the computer's swap or sleep file.
- Text written before the lock was set. Prep Stick overwrites it, then runs `VACUUM` and empties the WAL, but a USB stick's flash chip moves writes around (wear levelling), so old copies can stay readable to someone with lab tools. The UI says to set the lock before writing private things.

**Crypto** (RustCrypto, pure Rust, no TLS crate; `cargo deny check` passes):

- Key derivation: Argon2id (`argon2` 0.6), version 0x13, memory 131,072 KiB (128 MiB), 3 passes, 1 lane, 32-byte output, random 16-byte salt. The parameters are stored with the salt, so a later change does not break existing sticks.
- Cipher: XChaCha20-Poly1305 (`chacha20poly1305` 0.11) with a random 24-byte nonce per field per write. Random nonces are safe at this size (192 bits). Each field's associated data binds it to its row and column (for example `msg:content:<id>`), so a sealed value cannot be moved to another row or column without failing to open.
- Two keys: a random 32-byte data key encrypts the data; the passphrase key (from Argon2id) encrypts only the data key. Changing the passphrase re-wraps the data key and does not rewrite every message.
- The check value is the wrapped data key itself. A wrong passphrase gives a key that fails the Poly1305 tag check, which the crate compares in constant time. No hash of the passphrase is stored.
- Stored format: `e1:` + base64 (standard, padded) of nonce, ciphertext and tag, in the same TEXT columns.
- Lock metadata (version, Argon2 parameters, salt, wrapped key, auto-lock minutes) is one row in a `lock` table in `data/prepstick.sqlite`, written in the same transaction that encrypts the existing rows, so a pulled stick leaves the database either all plain or all sealed.

**Key in memory:** the data key lives only in the server process, only while unlocked. Locking drops it; the key bytes and the cipher state are zeroized on drop (`zeroize`, and the `zeroize` features of `argon2` and `chacha20poly1305`). The passphrase and the passphrase key are held in `Zeroizing` buffers and cleared after use. The JSON request body that carried the passphrase is a copy we cannot clear; it is freed with the request.

**Lock flow:** set, change and remove the passphrase on the computer only. Prep Stick starts locked when a passphrase is set. It locks after the auto-lock time with no use (default 15 minutes; 5, 15, 30, 60 or never), but not while an answer is being written. "Lock now" in the menu. Unlock attempts run one at a time.

**Phones over Wi-Fi:** unlocking happens on the computer. While locked, chats, notes and pins return `423 locked` to both the computer and phones; `/api/status` says `lock.locked` so each page shows its lock screen. The lock routes are computer only (not in `auth::lan_allowed`). Notes are open to phones once unlocked, like chats.

**No recovery.** A lost passphrase loses the chats, notes and pins. There is no reset code, no hint and no back door. The UI says so when the passphrase is set and on the unlock screen.

## Why

The threat is someone who gets the stick (lost, borrowed, or taken) while Prep Stick is not running or is locked. It does not cover malware on the computer while unlocked; nothing on a borrowed computer can.

Field-level encryption instead of a fully encrypted database (SQLCipher): SQLCipher would bring OpenSSL or another C crypto library into the build (against the no-TLS-crates rule and the pure-Rust preference) and changes the bundled SQLite build. Encrypting whole files at rest would mean rewriting the whole database on every save, which goes against "keep writes to the stick small".

XChaCha20-Poly1305 over AES-256-GCM: fast in software on old CPUs without AES instructions (the 8 GB baseline might be one), and the 192-bit nonce makes random nonces safe without a counter that must survive pulled sticks.

Argon2 parameters: on an Apple M3 Max (release build) 64 MiB with 3 passes takes 74 ms, 128 MiB with 2 passes 91 ms, and 128 MiB with 3 passes 140 ms. Argon2id is memory-bound, and an older 8 GB laptop without a GPU has a few times less memory bandwidth per core, so 128 MiB with 3 passes should take about 0.5 to 1 s there. 128 MiB for a second is fine next to the 4B model on 8 GB. The server logs how long each key derivation took (no secrets), so the baseline check is reading one log line.

Uploaded documents are not covered: their search index is FTS5 over plain passages, and an encrypted index would need decrypting the whole index into memory at unlock and give up the small-write design of the documents database. They are usually manuals and reference files the user copied in, not private writing. The UI says this plainly so nobody stores a private file there thinking it is locked.

Judge reasons in logs: the answer self-check logged the judge's reason, which can quote the answer. It no longer logs the reason or the danger-list topics, so `data/logs/prepstick.log` holds no chat text.

## Follow-up

- Check the unlock time on the 8 GB baseline laptop (`key derivation took N ms` in `data/logs/prepstick.log`). If it is over 1.5 s, add a new record with lower parameters; old sticks keep working because each stick stores its own.
- Photos attached to chats (Workstream A) are stored as files. Done: they are sealed with the data key (`2026-11-14-chat-photos-sealed.md`).
