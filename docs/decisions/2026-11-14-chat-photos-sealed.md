# Chat photos are sealed with the passphrase lock

- Date: 2026-11-14
- Status: accepted

## Decision

While the passphrase lock is set (`2026-11-14-encrypted-chats-and-notes.md`), each chat photo file (`data/images/<chat id>/<image id>.jpg`) holds the JPEG sealed with the data key as one value (`DataKey::seal`, XChaCha20-Poly1305, associated data `img:<chat id>:<image id>`, so a file cannot be moved to another chat or id). The file name stays the same; a sealed file starts with `e1:`, a plain one with the JPEG header.

- Setting the passphrase seals every photo already stored. Unlocking seals any plain photo left by a stick pulled mid-change. Removing the passphrase opens every photo back to a plain JPEG before the database is unsealed.
- Reading a photo (the image route, and the engine request) opens it with the key in memory. While locked, `/api/chats/...` (including photos and sending one) is `423 locked`, as for chat text.
- Not encrypted: the photo's id, its size in pixels (stored with the message), and roughly the file size.

## Why

Photos of labels, documents, or injuries can be as private as chat text, and the lock record listed them as owed. Sealing the whole file as one value reuses the lock's existing code and format (the same as the pins file), and the files are small (100 to 250 KB), so reading one into memory to open it costs little. The same caveat as for text applies: a photo stored before the lock was set may stay readable on the flash chip after it is overwritten.
