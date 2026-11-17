#!/usr/bin/env bash
# Write or check SHA256SUMS for a stick image folder or a mounted stick.
#
#   scripts/stick-sums.sh DIR            write DIR/SHA256SUMS (every file except data/, .fseventsd/ and itself)
#   scripts/stick-sums.sh --check DIR    check every line of DIR/SHA256SUMS
#
# make-stick.sh calls this. Run it again after anything changes the image, for example
# stapling the notarization ticket into Prep Stick.app (release.yml does).

set -euo pipefail

CHECK=0
if [[ "${1:-}" == "--check" ]]; then CHECK=1; shift; fi
DIR="${1:-}"
[[ -n "$DIR" && -d "$DIR" ]] || { echo "usage: $0 [--check] DIR" >&2; exit 2; }

if command -v sha256sum >/dev/null; then SUM=(sha256sum); else SUM=(shasum -a 256); fi

cd "$DIR"
if [[ "$CHECK" == 1 ]]; then
  [[ -f SHA256SUMS ]] || { echo "no SHA256SUMS in $DIR" >&2; exit 1; }
  "${SUM[@]}" -c --quiet SHA256SUMS
  echo "SHA256SUMS: $(wc -l < SHA256SUMS | tr -d ' ') files OK in $DIR" >&2
else
  # data/ is the user's folder (chats, settings) and changes on every run. .fseventsd is
  # the OS's folder (make-stick.sh puts an empty no_log in it); no release lists it.
  tmp="$(mktemp "${TMPDIR:-/tmp}/prepstick-sums.XXXXXX")"
  find . -type f ! -name SHA256SUMS ! -path './data/*' ! -path './.fseventsd/*' ! -name '._*' ! -name '.DS_Store' -print0 \
    | LC_ALL=C sort -z | xargs -0 "${SUM[@]}" > "$tmp"
  cp "$tmp" SHA256SUMS
  rm -f -- "$tmp"
  echo "SHA256SUMS: $(wc -l < SHA256SUMS | tr -d ' ') files in $DIR" >&2
fi
