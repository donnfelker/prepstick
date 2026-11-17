# Update file format (format 1)

A Prep Stick update file is `<name>.prepstick-update`. This page is the byte-level contract every launcher ever sold reads. The reader is `crates/update` (`prepstick-update`).

**Frozen.** Nothing in format 1 changes. A change to the envelope is a new format version that new launchers read alongside format 1, plus a decision record; update files keep using format 1 until every supported launcher reads the new one. New header fields may be added within format 1 (readers ignore unknown fields), but no field may be removed or change meaning.

Design and reasons: `docs/plans/2026-11-15-stick-updater.md`, `docs/decisions/2026-11-15-offline-update-files.md`, `docs/decisions/2026-11-15-update-envelope-v1.md`.

## Layout

All integers are little-endian.

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | magic, ASCII `PSUPDATE` |
| 8 | 2 | format version, u16 = `1` |
| 10 | 4 | `header_len`, u32, 1 to 4,194,304 |
| 14 | `header_len` | header, UTF-8 JSON (below) |
| 14 + `header_len` | 2 | `sig_count`, u16, 1 to 64 |
| ... | per signature | `key_id_len` u16 (1 to 64), `key_id` (UTF-8), signature (64 bytes) |
| `body_offset` | `body_bytes` | body: sealed chunks |

The file ends exactly at `body_offset + body_bytes`. A file that is shorter or longer is refused before any key is used.

A file whose first 8 bytes are not `PSUPDATE` is not an update file. A format version other than 1 (0 never existed) is from a later launcher: "This update needs a newer Prep Stick launcher. Download the bridge update from the download page."

## Header

JSON object, `snake_case`. It is signed but not encrypted, so the launcher can show the version and space numbers before decrypting anything. It holds nothing secret.

| Field | Type | Meaning |
|---|---|---|
| `version` | string | release version, semver (`1.7.0`) |
| `released` | string | release date, `YYYY-MM-DD` |
| `kind` | string | `full` or `addon`. Another value is a kind added later: treated like a newer format |
| `components` | [string] | component ids in this file (`app`, `model-standard`, `library-essentials`, `fallback`, ...). `fallback` is the `Read Without the App/` folder, a required component of every full file (`docs/fallback-folder.md`) |
| `body_bytes` | u64 | bytes of the encrypted body |
| `plain_bytes` | u64 | bytes of the plain tar stream; must equal `body_bytes - 16 * chunk_count` |
| `chunk_size` | u32 | plain bytes per chunk, 1024 to 16,777,216; 1,048,576 (1 MiB) in every real file |
| `nonce_prefix` | string | hex, 16 random bytes, new for every file |
| `body_sha256` | string | hex SHA-256 of the whole encrypted body |
| `min_stick_bytes` | u64 | the smallest stick (total bytes) the release fits |
| `entries_first` | string | path of the first body entry; for a full file, `launchers[0].path` |
| `launchers` | [Launcher] | the new launchers at the start of the body, in body order |
| `signing_key_ids` | [string] | ids of the keys that signed the file, in signature order |
| `recipients` | [Recipient] | the content key, wrapped once per launcher key |

`Launcher` = `{ "platform", "path", "bytes", "sha256" }`. `platform` is `<os>-<arch>` as Rust names them (`macos-aarch64`, `macos-x86_64`, `windows-x86_64`, `linux-x86_64`); `path` is `launcher/<platform>/<file>` (`prepstick` or `prepstick.exe`); `sha256` is the hex SHA-256 of the launcher file.

`Recipient` = `{ "key_id", "wrapped" }`. `wrapped` is standard padded base64 of 72 bytes: a 24-byte random nonce, then XChaCha20-Poly1305(launcher key, content key) with its 16-byte tag (32 + 16 bytes). The associated data is the ASCII bytes `PSUPDATE key wrap v1`, a zero byte, then the UTF-8 `key_id`.

## Signatures

Each signature is Ed25519 (strict verification) over the 32-byte digest

```
SHA-256( magic || format version (2 bytes) || header_len (4 bytes) || header bytes )
```

that is, everything before `sig_count`. The header holds `body_sha256`, so the signature also covers the body. A launcher accepts the file when at least one signature by a key id it trusts verifies. Signatures under unknown key ids are ignored, so a file signed by an old and a new key opens on both old and new launchers. None valid: "This file isn't a Prep Stick update, or it's damaged. Download it again."

## Body

The plain body is cut into chunks of `chunk_size` bytes; the last chunk may be shorter. An empty body is one empty chunk; otherwise no chunk is empty. Each chunk `i` (from 0) is sealed with XChaCha20-Poly1305 under the content key:

- nonce (24 bytes): `nonce_prefix` (16 bytes) then `i` as u64 LE (8 bytes)
- associated data: ASCII `PSUPDATE chunk v1`, a zero byte, `i` as u64 LE, then one byte: 1 for the last chunk, 0 otherwise
- output: ciphertext (same length as the chunk) then the 16-byte tag

Sealed chunks are stored back to back with no lengths: chunk `i` starts at `body_offset + i * (chunk_size + 16)`. The count is `ceil(body_bytes / (chunk_size + 16))`.

Binding the index makes a swapped or moved chunk fail at its position. The last-chunk flag makes a body cut at a chunk boundary fail. The nonce is derived, not stored, because the content key is random per file (the prefix only adds margin) and a derived nonce cannot be edited.

The chunk tags only prove the chunk was made by someone holding the content key, and a leaked launcher key gives the content key. So the reader also hashes the encrypted body as it reads and fails at the end if the hash is not the signed `body_sha256`. Nothing read from the body may be committed until the stream reports success (`BodyReader::finish`).

### Plain body

A tar stream (ustar/GNU headers, regular files only). Order:

1. Every `launcher/<platform>/<file>` entry, in `launchers` order.
2. `release.json` (written by `make-update.sh`, U3; read by the new launcher, not by the frozen part).
3. The release files, at their paths on the stick.

Entries carry no file modes (the builder writes 0644). The applying launcher marks programs executable by a name rule (`prepstick_apply::install::is_program`; `docs/decisions/2026-11-16-digital-edition-install.md`), so a new program name needs a line there.

## release.json (body content, not frozen)

`release.json` is read by the new launcher, never by the frozen part, so it may change with any release under its own `schema` number. Schema 1 (`crates/common/src/release.rs`, `docs/decisions/2026-11-16-release-json-schema.md`):

| Field | Type | Meaning |
|---|---|---|
| `schema` | u32 | `1`. A higher number gets the bridge message |
| `kind` | string | `full` or `addon`; equals the header's |
| `version` | string | equals the header's |
| `built` | string | `YYYY-MM-DD`; line 2 of `VERSION` after the update |
| `min_stick_bytes` | u64 | as in the header |
| `components` | [Component] | `{ "id", "required", "title"?, "version"?, "files": [{ "path", "sha256", "bytes" }] }` |
| `remove` | [string] | paths a full update deletes if present |
| `model_replacements` | {string: string} | every model id ever shipped to its replacement |
| `addons` | [AddonCompat] | `{ "component", "versions", "download"?, "must_replace" }` |
| `filesystem_features` | [string] | `large_files` when a file is over 4 GiB |

Paths are relative, `/` separated, unique without case, never under `data/`, `backups/` or `.update/`, and never `VERSION`, `SHA256SUMS` or `release.json`: the launcher writes those three after the update. Every listed file must be in the body at its path with its size. Applying: `crates/apply` (`docs/decisions/2026-11-16-applying-update-files.md`).

Building: `tools/make-update` (`scripts/make-update.sh`) writes `release.json` from a stick image, with the components in `docs/decisions/2026-11-16-update-file-components.md`. A full file lists the required components; an add-on file (`kind` `addon`, no launchers, `entries_first` `release.json`) lists one optional component with its own `version`. `make-stick.sh` writes the same release, with the image's optional components added, to the stick root, so a stick holds a `release.json` from the start.

## The hand-off (frozen)

An old launcher does only this:

1. Read the magic, format version, header and signatures (`UpdateFile::open`; no keys needed).
2. Verify a signature from a trusted key (`verify`).
3. Find its own key id in `recipients` and unwrap the content key (`unwrap_key`). No entry: "This Prep Stick can't open this update. Download the bridge update from the download page."
4. Find the `launchers` entry for its platform, decrypt the body from the start, and copy that entry to a new private folder in the computer's temp folder. The launchers come first, so only they are read. The launcher's SHA-256 and size must match the signed header; this is why the frozen part does not need the whole-body hash.
5. Mark it executable and run it as `<launcher> --apply <update file> --stick-root <stick root>`. Every future launcher accepts these two flags.

Everything else (`release.json`, space checks, the backup, writing files, the journal) is the new launcher's job. The launcher that runs the hand-off may also set `PREPSTICK_UPDATE_URL_FILE` and `PREPSTICK_UPDATE_CONFIRMED`; they are optional and a new launcher may ignore them (`docs/decisions/2026-11-16-update-screen-and-hand-off.md`).

## The update journal (format 1 frozen)

A launcher that applies a file writes `<stick>/.update/journal.json` before the stick is part old, part new, and deletes it last. Every launcher ever sold reads it at start, so a stick pulled mid-update can be finished by whichever launcher is left on it. Format 1 (`crates/apply/src/journal.rs`) is frozen:

| Field | Type | Meaning |
|---|---|---|
| `format` | u32 | `1` |
| `from` | string or null | version before the update |
| `to` | string | version after |
| `kind` | string | `full` or `addon` |
| `update_file` | string or null | the update file, as given to `--apply` |
| `body_sha256` | string | the file's signed `body_sha256`, to find it again by content |
| `staging_complete` | bool | every changed file is in `.update/staging/` and checked |
| `in_place` | bool | case 2: old files were deleted before their new copies were written |
| `backup` | string or null | where the `data/` backup went |
| `leave_out` | [string] | optional components the user left out |
| `steps` | [{ `to`, `bytes` }] | renames from `.update/staging/<to>` to `<to>`, in commit order |
| `done` | usize | `steps[..done]` are in place |
| `committed` | bool | every step is in place; only the cleanup is left |
| `cleanup` | [string] | paths deleted after the commit |
| `delete_update_file` | bool | delete the update file after the commit (it is on the stick) |

At start: with `staging_complete`, the launcher finishes the renames and the cleanup from the staged files, with no update file; without it, the launcher finds the file (`update_file`, else any file on the stick or in Downloads with this `body_sha256`) and runs the hand-off again.

A later launcher may write a journal with a higher `format`. Every format keeps `format`, `body_sha256` and `update_file` with these meanings. A launcher that can't read the rest finds the file the same way and runs the hand-off, since the launcher in that file wrote the journal. Only when no such file is here does it show "An update did not finish. Run it again to finish it." (`docs/decisions/2026-11-16-journal-format-frozen.md`).

## Keys

- **Signing keys**: Ed25519. The launcher embeds the public keys at build time from `PREPSTICK_SIGNING_PUBKEYS`.
- **Launcher keys**: 32-byte XChaCha20-Poly1305 keys, embedded at build time from `PREPSTICK_LAUNCHER_KEYS`.

Both are lists of `<id>:<64 hex digits>`, separated by commas or whitespace. Ids are 1 to 64 characters from `a-z 0-9 - _ .`. Ids starting with `test-` are refused by the build: those are the test keys in `crates/update/src/test_keys.rs`. With `PREPSTICK_REQUIRE_UPDATE_KEYS=1` a missing list fails the build (release builds). A build without keys (every dev build) lists update files but reports "This Prep Stick build can't read update files." Decision: `docs/decisions/2026-11-15-update-keys-at-build-time.md`.

## Where the launcher looks

At start: the stick root, `<stick>/updates/`, and the computer's Downloads folder. Only regular files whose name ends in `.prepstick-update` (any case) are read, and names starting with `._` (macOS metadata files on exFAT) are skipped. Only headers are read. The newest full file that is newer (Update) or the same version (Repair) is offered; an older one is refused ("This stick is newer (1.7.0) than this update (1.5.0)."). Add-ons are listed, the newest per component set.
