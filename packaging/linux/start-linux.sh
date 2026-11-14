#!/usr/bin/env bash
# Start Prep Stick on Linux.
#
# Many Linux systems mount USB sticks with "noexec", which stops programs from running
# straight off the stick. This script copies the Prep Stick program and its engine to
#   ~/.cache/prepstick/<version>/
# (only the first time, or when the stick has a newer version) and runs it from there.
# Your chats, the model, and the library stay on the stick.
#
# Run it by double-clicking (choose "Run" if asked), or from a terminal:
#   bash /media/$USER/PREPSTICK/start-linux.sh

# Re-run under bash if started with sh/dash.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail

STICK="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
SRC="$STICK/bin/linux-x64"
# PREPSTICK_CACHE overrides the copy location (for systems where the home folder is noexec).
CACHE_ROOT="${PREPSTICK_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/prepstick}"
LOG="$CACHE_ROOT/start-linux.log"

mkdir -p "$CACHE_ROOT"

fail() {
  local msg="$1"
  echo "Prep Stick could not start: $msg" >&2
  echo "$(date '+%F %T') error: $msg" >>"$LOG" 2>/dev/null || true
  # Double-clicked with no terminal: show the message in a window if we can.
  if [ ! -t 2 ]; then
    if command -v zenity >/dev/null 2>&1; then
      zenity --error --title="Prep Stick" --text="Prep Stick could not start.\n\n$msg" 2>/dev/null || true
    elif command -v kdialog >/dev/null 2>&1; then
      kdialog --title "Prep Stick" --error "Prep Stick could not start. $msg" 2>/dev/null || true
    elif command -v notify-send >/dev/null 2>&1; then
      notify-send "Prep Stick could not start" "$msg" 2>/dev/null || true
    fi
  fi
  exit 1
}

[ "$(uname -m)" = "x86_64" ] || fail "this stick has programs for 64-bit Intel and AMD computers (x86_64). This computer is $(uname -m)."
[ -f "$SRC/prepstick" ] || fail "the stick is missing bin/linux-x64/prepstick. See README.txt."

VERSION="dev"
[ -f "$SRC/VERSION" ] && VERSION="$(tr -cd 'A-Za-z0-9._-' < "$SRC/VERSION")"
[ -n "$VERSION" ] || VERSION="dev"
DEST="$CACHE_ROOT/$VERSION"

# What we copy: the launcher and every engine-* folder. A listing of names and sizes is
# the "stamp"; if the stick's files change, the stamp changes and we copy again.
stamp() {
  ( cd "$SRC" && find prepstick engine-* -type f -printf '%p %s\n' 2>/dev/null | LC_ALL=C sort )
}
WANT="$(stamp)"

if [ ! -f "$DEST/.stamp" ] || [ "$(cat "$DEST/.stamp")" != "$WANT" ]; then
  echo "Copying Prep Stick to $DEST (first start on this computer, about 140 MB)..." >&2
  TMP="$(mktemp -d "$CACHE_ROOT/.copy.XXXXXX")" || fail "cannot write to $CACHE_ROOT"
  cp "$SRC/prepstick" "$TMP/" || fail "copy failed (is the disk full?)"
  for d in "$SRC"/engine-*; do
    [ -d "$d" ] && cp -R "$d" "$TMP/"
  done
  chmod 755 "$TMP/prepstick"
  chmod 755 "$TMP"/engine-*/llama-server "$TMP"/engine-*/llama-bench "$TMP"/engine-*/whisper-server 2>/dev/null || true
  printf '%s' "$WANT" > "$TMP/.stamp"
  # Swap in atomically so a half-finished copy is never used.
  if [ -e "$DEST" ]; then
    OLD="$DEST.old.$$"
    mv "$DEST" "$OLD"
    mv "$TMP" "$DEST"
    rm -rf -- "$OLD"
  else
    mv "$TMP" "$DEST"
  fi
fi

# Home folders can be noexec too (rare). access(X_OK), which `[ -x ]` uses, fails on noexec
# mounts, so this catches it before we hand over.
[ -x "$DEST/prepstick" ] || fail "the copied program in $DEST cannot run. If your home folder is mounted noexec, run: PREPSTICK_CACHE=/some/exec/dir bash $STICK/start-linux.sh"

echo "$(date '+%F %T') start $VERSION from $STICK" >>"$LOG" 2>/dev/null || true
exec "$DEST/prepstick" --stick-root "$STICK" "$@"
