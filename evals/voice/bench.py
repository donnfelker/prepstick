#!/usr/bin/env python3
"""Voice test: word error rate, latency, real-time factor and memory per speech model.

Two modes:

  engine  Start whisper-server directly (loopback, random port and secret path, same flags as
          the launcher) for each model and setting, send every clip, measure. Used to choose
          the model (decision record 2026-11-14-speech-engine.md).

          bench.py engine --server PATH --model base.en=PATH --model small.en=PATH \
              [--threads 4] [--gpu] [--out results.json]

  app     Send every clip through a running Prep Stick's POST /api/transcribe (the whole path:
          upload, decode, resample, sidecar start on first use). Prints the same table.

          bench.py app --url http://127.0.0.1:PORT --token TOKEN [--ext wav|m4a]

Standard library only. The reference text is questions.json; WER uses a simple normalizer
(lowercase, no punctuation, numbers 0 to 99 as words, hyphens as spaces, a few British
spellings as US ones).
"""

import argparse
import json
import os
import re
import secrets
import socket
import subprocess
import sys
import time
import urllib.request
import uuid
import wave

HERE = os.path.dirname(os.path.abspath(__file__))

ONES = "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen".split()
# British spellings the models sometimes write; not counted as errors.
SPELLING = {"neighbour": "neighbor", "colour": "color", "centre": "center"}
TENS = "_ _ twenty thirty forty fifty sixty seventy eighty ninety".split()


def num_words(n: int) -> str:
    if n < 20:
        return ONES[n]
    if n < 100:
        t, o = divmod(n, 10)
        return TENS[t] + ("" if o == 0 else " " + ONES[o])
    return str(n)


def normalize(text: str) -> list[str]:
    t = text.lower().replace("-", " ")
    t = re.sub(r"\d+", lambda m: num_words(int(m.group())), t)
    t = re.sub(r"[^a-z' ]+", " ", t)
    t = t.replace("'", "")
    return [SPELLING.get(w, w) for w in t.split()]


def wer_counts(ref: list[str], hyp: list[str]) -> int:
    """Edit distance in words (substitutions + deletions + insertions)."""
    prev = list(range(len(hyp) + 1))
    for i, r in enumerate(ref, 1):
        cur = [i] + [0] * len(hyp)
        for j, h in enumerate(hyp, 1):
            cur[j] = min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (r != h))
        prev = cur
    return prev[-1]


def duration(path: str) -> float:
    if path.endswith(".wav"):
        with wave.open(path) as w:
            return w.getnframes() / w.getframerate()
    out = subprocess.run(["afinfo", path], capture_output=True, text=True).stdout
    m = re.search(r"estimated duration: ([\d.]+)", out)
    return float(m.group(1)) if m else 0.0


def multipart(fields: dict, file_field: str, path: str, content_type: str):
    boundary = uuid.uuid4().hex
    body = b""
    for k, v in fields.items():
        body += f"--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n".encode()
    with open(path, "rb") as f:
        data = f.read()
    name = os.path.basename(path)
    body += (
        f"--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{name}\"\r\n"
        f"Content-Type: {content_type}\r\n\r\n"
    ).encode() + data + f"\r\n--{boundary}--\r\n".encode()
    return body, f"multipart/form-data; boundary={boundary}"


def free_port() -> int:
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def rss_mb(pid: int) -> float:
    out = subprocess.run(["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    return int(out) / 1024 if out else 0.0


def load_questions():
    with open(os.path.join(HERE, "questions.json")) as f:
        return json.load(f)["questions"]


def score(rows):
    errs = sum(r["errors"] for r in rows)
    words = sum(r["ref_words"] for r in rows)
    return errs / words if words else 0.0


def print_rows(label, rows):
    print(f"\n== {label}")
    for r in rows:
        flag = "" if r["errors"] == 0 else f"  [{r['errors']} err]"
        print(f"{r['id']}  {r['seconds']:.2f}s audio  {r['latency']:.2f}s  {r['text']}{flag}")
    lat = sorted(r["latency"] for r in rows)
    audio = sum(r["seconds"] for r in rows)
    print(
        f"WER {score(rows) * 100:.1f}%  sentences wrong {sum(1 for r in rows if r['errors'])}/{len(rows)}  "
        f"latency median {lat[len(lat) // 2]:.2f}s max {lat[-1]:.2f}s  RTF {sum(lat) / audio:.3f}"
    )


def run_engine(args):
    qs = load_questions()
    results = {}
    for spec in args.model:
        name, path = spec.split("=", 1)
        port = free_port()
        secret = "/" + secrets.token_hex(16)
        cmd = [
            args.server, "--host", "127.0.0.1", "--port", str(port), "--model", path,
            "--threads", str(args.threads), "--request-path", secret,
            "--public", os.path.join(HERE, "no-such-folder"), "--language", "en",
            "--no-timestamps", "--suppress-nst",
        ]
        if not args.gpu:
            cmd.append("--no-gpu")
        t0 = time.time()
        proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        base = f"http://127.0.0.1:{port}{secret}"
        while True:
            try:
                with urllib.request.urlopen(base + "/health", timeout=1) as r:
                    if r.status == 200:
                        break
            except Exception:
                pass
            if proc.poll() is not None:
                sys.exit(f"{name}: whisper-server exited {proc.returncode}")
            time.sleep(0.05)
        load_s = time.time() - t0
        idle_rss = rss_mb(proc.pid)
        peak = idle_rss
        rows = []
        for q in qs:
            wav = os.path.join(HERE, "audio", q["id"] + ".wav")
            fields = {"response_format": "json", "temperature": "0.0"}
            if args.prompt:
                fields["prompt"] = args.prompt
            body, ctype = multipart(fields, "file", wav, "audio/wav")
            req = urllib.request.Request(base + "/inference", data=body, headers={"Content-Type": ctype})
            t = time.time()
            with urllib.request.urlopen(req, timeout=300) as r:
                text = json.load(r)["text"].strip()
            lat = time.time() - t
            peak = max(peak, rss_mb(proc.pid))
            ref, hyp = normalize(q["text"]), normalize(text)
            rows.append({"id": q["id"], "seconds": duration(wav), "latency": lat, "text": text,
                         "errors": wer_counts(ref, hyp), "ref_words": len(ref)})
        proc.terminate()
        proc.wait(10)
        label = f"{name} ({'GPU' if args.gpu else f'CPU {args.threads} threads'})"
        print_rows(label, rows)
        print(f"load {load_s:.2f}s  RSS idle {idle_rss:.0f} MB  peak {peak:.0f} MB")
        results[name] = {"setting": label, "load_s": load_s, "rss_idle_mb": idle_rss,
                         "rss_peak_mb": peak, "wer": score(rows), "rows": rows}
    if args.out:
        with open(args.out, "w") as f:
            json.dump(results, f, indent=1)


def run_app(args):
    qs = load_questions()
    rows = []
    ctype = "audio/wav" if args.ext == "wav" else "audio/mp4"
    for q in qs:
        path = os.path.join(HERE, "audio", f"{q['id']}.{args.ext}")
        body, mp = multipart({}, "audio", path, ctype)
        req = urllib.request.Request(
            args.url.rstrip("/") + "/api/transcribe", data=body,
            headers={"Content-Type": mp, "X-Prepstick-Token": args.token},
        )
        t = time.time()
        with urllib.request.urlopen(req, timeout=300) as r:
            text = json.load(r)["text"].strip()
        lat = time.time() - t
        ref, hyp = normalize(q["text"]), normalize(text)
        rows.append({"id": q["id"], "seconds": duration(path), "latency": lat, "text": text,
                     "errors": wer_counts(ref, hyp), "ref_words": len(ref)})
    print_rows(f"app /api/transcribe ({args.ext})", rows)
    if args.out:
        with open(args.out, "w") as f:
            json.dump({"setting": f"app /api/transcribe ({args.ext})", "wer": score(rows), "rows": rows}, f, indent=1)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="mode", required=True)
    e = sub.add_parser("engine")
    e.add_argument("--server", required=True)
    e.add_argument("--model", action="append", required=True, help="NAME=PATH")
    e.add_argument("--threads", type=int, default=4)
    e.add_argument("--gpu", action="store_true")
    e.add_argument("--prompt", help="initial prompt sent with each clip (vocabulary hint)")
    e.add_argument("--out")
    a = sub.add_parser("app")
    a.add_argument("--url", required=True)
    a.add_argument("--token", required=True)
    a.add_argument("--ext", choices=["wav", "m4a"], default="wav")
    a.add_argument("--out")
    args = p.parse_args()
    run_engine(args) if args.mode == "engine" else run_app(args)


if __name__ == "__main__":
    main()
