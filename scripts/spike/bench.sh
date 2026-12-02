#!/usr/bin/env bash
# Prep Stick spike benchmark (macOS and Linux).
#
# Measures, against a stick root:
#   1. sequential read speed of the model file (page cache dropped or bypassed when possible)
#   2. engine load time: llama-server start until GET /health returns 200
#   3. time to first token and generation speed from one real streamed chat request
#   4. prompt and generation speed from llama-bench (pp512, tg128)
#
# Output: a markdown table row (for docs/spike-results.md) and a JSON object.
#
# Usage:
#   scripts/spike/bench.sh STICK_ROOT [--label NAME] [--engine-dir DIR] [--model FILE]
#                          [--port N] [--ctx N] [--cpu-only] [--skip-bench] [--json-out FILE]
#
#   --cpu-only   keep all layers on the CPU (--device none, -ngl 0). On a GPU machine this
#                is a rough stand-in for a no-GPU laptop; it is not the Gate 1 baseline.
#   --ctx N      context size (default: the model's context_length in models/manifest.json)
#
# Needs: bash, python3 (standard library only), curl is not required.
# For a true cold read on macOS run `sudo -v` first so the script can call `purge`.
# On Linux the script drops the model's pages with posix_fadvise (no root needed).
# Everything talks to 127.0.0.1 only.

set -euo pipefail

usage() { sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit "${1:-0}"; }

[[ $# -ge 1 ]] || usage 2
case "$1" in -h|--help) usage 0 ;; esac

STICK="$(cd "$1" && pwd)"; shift
LABEL="$(hostname -s 2>/dev/null || hostname)"
ENGINE_DIR=""
MODEL=""
PORT=""
CTX=""
CPU_ONLY=0
SKIP_BENCH=0
JSON_OUT=""
PROMPT="Explain in about 150 words how to make water safe to drink by boiling it."
MAXTOK=256

while [[ $# -gt 0 ]]; do
  case "$1" in
    --label) LABEL="$2"; shift 2 ;;
    --engine-dir) ENGINE_DIR="$2"; shift 2 ;;
    --model) MODEL="$2"; shift 2 ;;
    --port) PORT="$2"; shift 2 ;;
    --ctx) CTX="$2"; shift 2 ;;
    --skip-bench) SKIP_BENCH=1; shift ;;
    --cpu-only) CPU_ONLY=1; shift ;;
    --json-out) JSON_OUT="$2"; shift 2 ;;
    -h|--help) usage 0 ;;
    *) echo "unknown option: $1" >&2; usage 2 ;;
  esac
done

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LIB="$HERE/benchlib.py"
command -v python3 >/dev/null || { echo "python3 is required" >&2; exit 1; }
py() { python3 "$LIB" "$@"; }

OS="$(uname -s)"
ARCH="$(uname -m)"

# ---- host facts ----
if [[ "$OS" == "Darwin" ]]; then
  CPU="$(sysctl -n machdep.cpu.brand_string)"
  RAM_BYTES="$(sysctl -n hw.memsize)"
  OS_VER="macOS $(sw_vers -productVersion)"
else
  CPU="$(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2- | sed 's/^ *//')"
  RAM_BYTES="$(( $(grep MemTotal /proc/meminfo | awk '{print $2}') * 1024 ))"
  OS_VER="$( (. /etc/os-release 2>/dev/null && echo "$PRETTY_NAME") || uname -r)"
fi
RAM_GIB="$(python3 -c "print(round($RAM_BYTES/1024**3,1))")"

# ---- engine ----
if [[ -z "$ENGINE_DIR" ]]; then
  if [[ "$OS" == "Darwin" ]]; then
    for d in "$STICK/Prep Stick.app/Contents/MacOS/engine-metal" "$STICK/bin/macos/engine-metal"; do
      [[ -x "$d/llama-server" ]] && { ENGINE_DIR="$d"; break; }
    done
  else
    for b in vulkan cpu cpu-avx2 cpu-baseline; do
      d="$STICK/bin/linux-x64/engine-$b"
      [[ -x "$d/llama-server" ]] && { ENGINE_DIR="$d"; break; }
    done
  fi
fi
[[ -n "$ENGINE_DIR" && -x "$ENGINE_DIR/llama-server" ]] || { echo "no llama-server found; pass --engine-dir" >&2; exit 1; }
BACKEND="$(basename "$ENGINE_DIR" | sed 's/^engine-//')"
SERVER_DEV=()
BENCH_DEV=()
if [[ "$CPU_ONLY" == 1 ]]; then
  BACKEND="$BACKEND (cpu-only)"
  SERVER_DEV=(--device none --gpu-layers 0)
  BENCH_DEV=(-ngl 0)
fi
ENGINE_VER="$("$ENGINE_DIR/llama-server" --version 2>&1 | grep -m1 -o 'build [0-9]*' || echo unknown)"

# ---- model ----
if [[ -z "$MODEL" ]]; then
  MODEL="$STICK/models/$(py manifest-model "$STICK")"
fi
[[ -f "$MODEL" ]] || { echo "model not found: $MODEL" >&2; exit 1; }
[[ -n "$CTX" ]] || CTX="$(py manifest-ctx "$STICK" "$(basename "$MODEL")")"
MODEL_BYTES="$(wc -c < "$MODEL" | tr -d ' ')"
FS="$(df -P "$MODEL" | awk 'NR==2{print $1}')"

[[ -n "$PORT" ]] || PORT="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')"
BASE="http://127.0.0.1:$PORT"
LOG="$(mktemp -t prepstick-bench.XXXXXX)"
SERVER_PID=""
cleanup() { [[ -n "$SERVER_PID" ]] && kill "$SERVER_PID" 2>/dev/null || true; }
trap cleanup EXIT

echo "== Prep Stick spike: $LABEL" >&2
echo "   host:   $CPU, ${RAM_GIB} GiB, $OS_VER ($ARCH)" >&2
echo "   engine: $ENGINE_DIR ($ENGINE_VER)" >&2
echo "   model:  $MODEL ($MODEL_BYTES bytes) on $FS" >&2

# ---- 1. read speed ----
echo "-- 1/4 sequential read of the model file" >&2
READ_JSON="$(py readspeed "$MODEL")"
echo "   $READ_JSON" >&2

# ---- 2. engine load ----
echo "-- 2/4 engine load (cold as the OS allows)" >&2
LOAD_CACHE="$(py evict "$MODEL")"
# Flags match docs/engine.md (what the launcher passes).
"$ENGINE_DIR/llama-server" \
  --host 127.0.0.1 --port "$PORT" \
  --model "$MODEL" --alias bench \
  --ctx-size "$CTX" --parallel 1 \
  --jinja --no-webui --offline \
  --cache-ram 0 \
  ${SERVER_DEV[@]+"${SERVER_DEV[@]}"} \
  >"$LOG" 2>&1 &
SERVER_PID=$!
HEALTH_JSON="$(py wait-health "$BASE" 300)"
echo "   $HEALTH_JSON (cache: $LOAD_CACHE)" >&2
if ! grep -q '"ready_s": [0-9]' <<<"$HEALTH_JSON"; then
  echo "engine did not become ready; last log lines:" >&2; tail -20 "$LOG" >&2; exit 1
fi

# ---- 3. one real chat request ----
echo "-- 3/4 streamed chat request" >&2
CHAT_JSON="$(py chat "$BASE" "$PROMPT" "$MAXTOK")"
echo "   $CHAT_JSON" >&2
kill "$SERVER_PID" 2>/dev/null || true
wait "$SERVER_PID" 2>/dev/null || true
SERVER_PID=""

# ---- 4. llama-bench ----
BENCH_JSON="null"
if [[ "$SKIP_BENCH" == 0 && -x "$ENGINE_DIR/llama-bench" ]]; then
  echo "-- 4/4 llama-bench (pp512, tg128, 3 reps)" >&2
  BENCH_JSON="$("$ENGINE_DIR/llama-bench" ${BENCH_DEV[@]+"${BENCH_DEV[@]}"} -m "$MODEL" -p 512 -n 128 -r 3 -o json 2>/dev/null \
    | python3 -c '
import json,sys
rows=json.load(sys.stdin)
out={}
for r in rows:
    key="pp%d"%r["n_prompt"] if r["n_prompt"] else "tg%d"%r["n_gen"]
    out[key]={"avg_ts":round(r["avg_ts"],1),"stddev_ts":round(r["stddev_ts"],2)}
out["threads"]=rows[0].get("n_threads")
out["n_gpu_layers"]=rows[0].get("n_gpu_layers")
print(json.dumps(out))')"
  echo "   $BENCH_JSON" >&2
else
  echo "-- 4/4 llama-bench skipped" >&2
fi

# ---- report ----
RESULT="$(LABEL="$LABEL" CPU="$CPU" RAM_GIB="$RAM_GIB" OS_VER="$OS_VER" ARCH="$ARCH" \
  BACKEND="$BACKEND" ENGINE_VER="$ENGINE_VER" MODEL="$(basename "$MODEL")" MODEL_BYTES="$MODEL_BYTES" \
  FS="$FS" LOAD_CACHE="$LOAD_CACHE" CTX="$CTX" \
  READ_JSON="$READ_JSON" HEALTH_JSON="$HEALTH_JSON" CHAT_JSON="$CHAT_JSON" BENCH_JSON="$BENCH_JSON" \
  python3 - <<'PY'
import json, os
e = os.environ
read = json.loads(e["READ_JSON"]); health = json.loads(e["HEALTH_JSON"])
chat = json.loads(e["CHAT_JSON"]); bench = json.loads(e["BENCH_JSON"])
tg = (bench or {}).get("tg128", {}).get("avg_ts")
load = health.get("ready_s")
gate_tok = chat.get("gen_tok_s") or tg
res = {
    "label": e["LABEL"], "cpu": e["CPU"], "ram_gib": float(e["RAM_GIB"]), "os": e["OS_VER"],
    "arch": e["ARCH"], "backend": e["BACKEND"], "engine": e["ENGINE_VER"], "model": e["MODEL"],
    "model_bytes": int(e["MODEL_BYTES"]), "model_device": e["FS"], "ctx_size": int(e["CTX"]),
    "read": read, "load": dict(health, cache=e["LOAD_CACHE"]), "chat": chat, "llama_bench": bench,
    "gate1": {"load_under_30s": load is not None and load < 30,
              "tok_s_8_plus": gate_tok is not None and gate_tok >= 8},
}
f = lambda v, d=1: "n/a" if v is None else f"{v:.{d}f}"
row = "| {label} | {cpu}, {ram} GiB | {os} | {backend} | {read} ({rc}) | {load} ({lc}) | {ttft} | {chat_tps} | {pp} | {tg} |".format(
    label=e["LABEL"], cpu=e["CPU"], ram=e["RAM_GIB"], os=e["OS_VER"], backend=e["BACKEND"],
    read=f(read.get("mb_per_s"), 0), rc=read.get("cache"), load=f(load, 1), lc=e["LOAD_CACHE"],
    ttft=f(chat.get("ttft_s"), 2), chat_tps=f(chat.get("gen_tok_s")),
    pp=f((bench or {}).get("pp512", {}).get("avg_ts")), tg=f(tg))
print(json.dumps({"row": row, "result": res}))
PY
)"

echo
echo "| Machine | CPU, RAM | OS | Engine | Read MB/s (cache) | Load s (cache) | TTFT s | Chat tok/s | pp512 t/s | tg128 t/s |"
echo "|---|---|---|---|---|---|---|---|---|---|"
python3 -c 'import json,sys; print(json.loads(sys.argv[1])["row"])' "$RESULT"
echo
python3 -c 'import json,sys; print(json.dumps(json.loads(sys.argv[1])["result"], indent=2))' "$RESULT" | tee ${JSON_OUT:+"$JSON_OUT"}
