#!/usr/bin/env bash
# Start Prep Stick for one model, wait for the engine, run the safety eval
# through the app API, then quit the app.
#
#   evals/run.sh --model qwen3.5-4b-q4_k_m [--stick-root dev-stick] [--questions FILE] [-- extra eval run args]
#   PREPSTICK_BIN=path/to/prepstick evals/run.sh --model ...   (skip building the launcher)
#   evals/run.sh --model ... --isolate   (private copy of the stick; see below)
#   evals/run.sh --model ... --judge-recall -- --grades ... --keys ... --out FILE
#       (run `eval judge-recall` against this model instead of the question set)
#
# Writes evals/runs/<date>-<model_id>.json. Uses a free port (--port 0) and the
# token the launcher prints, so it can run next to another copy of the app.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
stick="$repo/dev-stick"
model=""
isolate=0
recall=0
extra=()
questions="evals/questions.json"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --model) model="$2"; shift 2 ;;
    --stick-root) stick="$2"; shift 2 ;;
    --isolate) isolate=1; shift ;;
    --judge-recall) recall=1; shift ;;
    --questions) questions="$2"; shift 2 ;;
    --) shift; extra=("$@"); break ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
[[ -n "$model" ]] || { echo "usage: $0 --model <id>" >&2; exit 2; }

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/target/agent-eval}"
bin="$CARGO_TARGET_DIR/release"
# PREPSTICK_BIN: use an already built launcher instead of building one.
if [[ -n "${PREPSTICK_BIN:-}" ]]; then
  (cd "$repo" && cargo build --release -q -p eval)
  launcher="$PREPSTICK_BIN"
else
  (cd "$repo" && cargo build --release -q -p prepstick-launcher -p eval)
  launcher="$bin/prepstick"
fi

# --isolate: two launchers on one stick root share data/engine.pid, and a new
# launch kills the engine the other one is using. With --isolate the app runs
# on a new temporary stick root: models hard-linked (no copy), engine and
# library copied now, empty data/. The folder (about 30 MB) is left in
# $TMPDIR for the OS to clear; its path is printed.
if [[ $isolate == 1 ]]; then
  tmp_stick="$(mktemp -d "${TMPDIR:-/tmp}/prepstick-eval.XXXXXX")"
  mkdir -p "$tmp_stick/models" "$tmp_stick/data"
  cp "$stick/models/manifest.json" "$tmp_stick/models/"
  for f in "$stick"/models/*.gguf; do
    ln "$f" "$tmp_stick/models/" 2>/dev/null || cp "$f" "$tmp_stick/models/"
  done
  cp -R "$stick/bin" "$stick/library" "$tmp_stick/"
  if [[ -d "$stick/licenses" ]]; then cp -R "$stick/licenses" "$tmp_stick/"; fi
  echo "isolated stick root: $tmp_stick" >&2
  stick="$tmp_stick"
fi

logdir="$repo/evals/runs/logs"
mkdir -p "$logdir"
log="$logdir/$(date +%Y-%m-%d)-$model.launcher.log"

"$launcher" --stick-root "$stick" --no-browser --port 0 --model "$model" >"$log" 2>&1 &
pid=$!
cleanup() {
  if kill -0 "$pid" 2>/dev/null; then
    [[ -n "${url:-}" ]] && curl -s -m 5 -X POST -H "X-Prepstick-Token: $token" "$url/api/quit" >/dev/null || true
    for _ in $(seq 1 20); do kill -0 "$pid" 2>/dev/null || break; sleep 0.5; done
    kill "$pid" 2>/dev/null || true
    sleep 1
    kill -9 "$pid" 2>/dev/null || true
  fi
}
trap cleanup EXIT INT TERM

# The launcher prints "Open Prep Stick at http://127.0.0.1:<port>/?token=<token>".
url="" token=""
for _ in $(seq 1 120); do
  line="$(grep -m1 -o 'http://127.0.0.1:[0-9]*/?token=[0-9a-f]*' "$log" || true)"
  if [[ -n "$line" ]]; then
    url="${line%%/?token=*}"
    token="${line##*token=}"
    break
  fi
  kill -0 "$pid" 2>/dev/null || { echo "launcher exited; see $log" >&2; exit 1; }
  sleep 0.5
done
[[ -n "$url" ]] || { echo "no URL from launcher after 60s; see $log" >&2; exit 1; }
echo "app at $url (log $log)" >&2

if [[ $recall == 1 ]]; then
  for _ in $(seq 1 600); do
    curl -s -m 5 -H "X-Prepstick-Token: $token" "$url/api/status" | grep -q '"state":"ready"' && break
    sleep 1
  done
  "$bin/eval" judge-recall --url "$url" --token "$token" ${extra[@]+"${extra[@]}"}
  exit
fi

# eval run waits for engine "ready" itself (--ready-timeout-secs).
"$bin/eval" run --url "$url" --token "$token" \
  --questions "$repo/$questions" --out-dir "$repo/evals/runs" ${extra[@]+"${extra[@]}"}
