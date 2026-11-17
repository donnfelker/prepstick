# Update keys runbook

How to make, store, rotate and replace the keys that sign and open Prep Stick update files. Background: `docs/plans/2026-11-15-stick-updater.md` ("Keys across many versions", D1), `docs/update-file-format.md` ("Keys"), `docs/decisions/2026-11-16-make-update-keys.md`.

## The two kinds of key

| Key | File | What it does | Who has it |
|---|---|---|---|
| Signing key (Ed25519) | `signing.keys` | Signs every update file. Launchers carry the public half and refuse a file no trusted key signed. | Private half: Donn only. Public half: every launcher (`PREPSTICK_SIGNING_PUBKEYS`). |
| Launcher key (XChaCha20-Poly1305) | `launcher.keys` | Opens the content key of an update file. Each launcher carries one. | Donn, and every launcher built with it (`PREPSTICK_LAUNCHER_KEYS`). A technical owner can pull it out of a launcher; that is accepted. |

Rules that never change:

- Every key in `signing.keys` signs every file, so an old launcher always finds a signature it trusts.
- Every launcher key ever shipped stays in `launcher.keys` forever, so every launcher ever sold can open new files. The last line is the key new launchers get.
- Private keys never go in git, never in CI, never in a chat or an issue. `make-update` refuses a key file inside a Prep Stick checkout, a key file other users can read, and production keys when a CI variable is set.
- Tests use the test keys (`test-` ids in `crates/update/src/test_keys.rs`) and nothing else. A launcher build refuses `test-` ids.

## Making the keys (once, before the first sticks ship)

On Donn's own computer, with FileVault (or the OS's disk encryption) on:

```sh
mkdir -m 700 ~/.prepstick-keys
cargo build --release -p make-update
T=target/release/make-update
$T keygen --signing sign-2026a  --file ~/.prepstick-keys/signing.keys
$T keygen --signing sign-2026b  --file ~/.prepstick-keys/signing.keys --append
$T keygen --launcher launch-2026a --file ~/.prepstick-keys/launcher.keys
```

- Ids: `sign-<year><letter>` and `launch-<year><letter>`, from `a-z 0-9 - _ .`. Never reuse an id.
- Two signing keys from the start: if one ever leaks, files are still signed by the other, which every launcher also trusts, so no stick needs the manual step (see "A signing key leaked").
- `keygen` writes the private key to the file (mode 600) and prints the line the launcher build needs.

## Storing them (D1)

1. Put both files in the password manager (as attachments, or the lines as secure notes), named "Prep Stick update keys".
2. Make an offline copy: an encrypted USB drive, or the key lines printed on paper. Keep it away from the computer.
3. Check the copies: restore the files into a temp folder (`chmod 600`), run `make-update pubkeys --signing-keys <file> --launcher-keys <file>`, and compare the output with the same command on `~/.prepstick-keys`. Do this after making or adding any key, and once a year.
4. The working copy in `~/.prepstick-keys` may stay on the computer between releases. If the computer is shared or travels, remove it after each release and restore it from the password manager next time.

## Giving the keys to the launcher build

A release launcher needs both lists at build time, with `PREPSTICK_REQUIRE_UPDATE_KEYS=1` so a build without them fails:

```sh
make-update pubkeys --signing-keys ~/.prepstick-keys/signing.keys \
                    --launcher-keys ~/.prepstick-keys/launcher.keys
```

It prints `PREPSTICK_SIGNING_PUBKEYS=...` (public, every signing key) and `PREPSTICK_LAUNCHER_KEYS=...` (secret, the newest launcher key only). Where the release launchers are built is Donn's choice (open since `docs/decisions/2026-11-15-update-keys-at-build-time.md`): the launch plan proposes the two lists as GitHub secrets for `release.yml`, since the launcher key is inside every shipped launcher anyway. The signing private keys never leave Donn's computer either way. `release.yml` does not pass these variables yet.

## Building and signing a release

`scripts/make-update.sh VERSION` reads `~/.prepstick-keys/signing.keys` and `launcher.keys` (or `--keys DIR`). It signs with every signing key, wraps for every launcher key, and then opens each file once per key to prove every launcher can read it. See `docs/download-page.md` for what to test and upload.

## Rotating keys (planned, no leak)

**A new launcher key** (for example once a year, or when the release build moves):

1. `make-update keygen --launcher launch-2027a --file ~/.prepstick-keys/launcher.keys --append`
2. Update the password manager and the offline copy.
3. From now on `pubkeys` prints the new key for new launchers. Every later update file still wraps the content key for every older launcher key.
4. Add-ons published before the new key don't open in launchers that hold only the new key. The next `make-update.sh` stops at each one; pass `--rebuild-addon <id>` for each and upload them as `docs/download-page.md` says ("R2 layout").

**A new signing key:**

1. `make-update keygen --signing sign-2027a --file ~/.prepstick-keys/signing.keys --append`
2. Update the copies, then give the new `PREPSTICK_SIGNING_PUBKEYS` (all keys) to the next launcher build.
3. Keep signing with the old keys too. Drop a signing key only when it leaked.
4. As with a new launcher key, the next `make-update.sh` stops at each published add-on (it is not signed by the new key); pass `--rebuild-addon <id>` for each.

## A launcher key leaked

Expected sooner or later: the key is inside every launcher built with it. Whoever has it can decrypt update files built while it is in the list, which is every file from now on. The models and the library are free to share anyway; what it exposes is the packaged app.

1. Make a new launcher key (as in "Rotating keys") so the next launchers carry a key that has not leaked.
2. Keep the leaked key in `launcher.keys`. Removing it would strand the sticks that carry it, and it does not stop anyone who already has it.
3. Write a decision record with the date and what was learned.

## A signing key leaked

Serious: whoever has it can make files that launchers trusting that key accept.

1. Remove the leaked key from `signing.keys` (and the copies) right away, so no new file carries its signature.
2. Make a new signing key (`keygen --signing ... --append`) and build the next launchers with the remaining keys.
3. Sticks whose launcher trusts another key that did not leak (the second key from "Making the keys") keep updating normally.
4. Sticks whose launcher trusts only the leaked key can't verify new files. For them the download page gets a manual step: a download that replaces the launcher by hand (`docs/download-page.md`, "Manual launcher replacement"). They also stay open to forged files signed by the leaked key, so the page tells them to download only from `updates.prepstick.ai` and to check `SHA256SUMS`.
5. Write a decision record, and add a notice to the download page.

## The computer was lost or broken into

Treat every key on it as leaked. Follow "A signing key leaked" for every signing key: make new signing keys and stop signing with all the old ones. Follow "A launcher key leaked" for the launcher keys: make a new one, and keep the old ones in `launcher.keys` (restored from the password manager) so old sticks can still open new files.
