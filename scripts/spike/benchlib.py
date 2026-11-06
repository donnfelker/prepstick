#!/usr/bin/env python3
"""Helpers for scripts/spike/bench.sh (macOS and Linux).

Standard library only. Talks to llama-server on 127.0.0.1 and nothing else.

Subcommands:
  now                       print a monotonic-ish wall clock in seconds (float)
  evict FILE                drop FILE's pages from the page cache if the OS lets us
  readspeed FILE            sequential read of FILE, print JSON {mb_per_s, seconds, bytes, cache}
  wait-health URL TIMEOUT   poll URL/health, print JSON {up_s, ready_s, statuses}
  chat URL PROMPT MAXTOK    one streamed chat request, print JSON with TTFT and timings
  manifest-model STICK      print the file name of the first standard-tier model in the manifest
  manifest-ctx STICK FILE   print context_length for FILE from the manifest (8192 if missing)
"""

import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request

CHUNK = 8 * 1024 * 1024


def now():
    return time.time()


def evict(path):
    """Try to make the next read of `path` come from the device, not RAM.

    Returns a short label saying what worked. Order:
    1. Linux: posix_fadvise(DONTNEED) on the file. Works without root for clean pages.
    2. macOS: `sudo -n purge` (only if sudo needs no password).
    3. Nothing worked: the read may be warm.
    """
    if hasattr(os, "posix_fadvise") and sys.platform.startswith("linux"):
        try:
            fd = os.open(path, os.O_RDONLY)
            try:
                os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
            finally:
                os.close(fd)
            return "fadvise-dontneed"
        except OSError:
            pass
    if sys.platform == "darwin":
        try:
            r = subprocess.run(["sudo", "-n", "purge"], capture_output=True, timeout=120)
            if r.returncode == 0:
                return "purge"
        except (OSError, subprocess.TimeoutExpired):
            pass
    return "none"


def readspeed(path):
    method = evict(path)
    fd = os.open(path, os.O_RDONLY)
    nocache = False
    if sys.platform == "darwin":
        try:
            import fcntl

            fcntl.fcntl(fd, 48, 1)  # F_NOCACHE: do not add these pages to the cache
            nocache = True
        except (OSError, ImportError):
            pass
    total = 0
    t0 = time.perf_counter()
    try:
        while True:
            b = os.read(fd, CHUNK)
            if not b:
                break
            total += len(b)
    finally:
        os.close(fd)
    secs = time.perf_counter() - t0
    if nocache:
        method = method + "+f_nocache" if method != "none" else "f_nocache-only"
    if sys.platform.startswith("linux"):
        # Leave the cache cold for the engine load that follows.
        evict(path)
    return {
        "bytes": total,
        "seconds": round(secs, 3),
        "mb_per_s": round(total / 1e6 / secs, 1) if secs > 0 else None,
        "cache": method,
    }


def wait_health(base, timeout):
    """Poll GET /health. llama-server answers 503 while loading and 200 when ready."""
    t0 = now()
    up_s = None
    statuses = []
    while now() - t0 < timeout:
        try:
            with urllib.request.urlopen(base + "/health", timeout=2) as r:
                code = r.status
                body = r.read().decode("utf-8", "replace")
        except urllib.error.HTTPError as e:
            code = e.code
            body = e.read().decode("utf-8", "replace")
        except (urllib.error.URLError, ConnectionError, TimeoutError, OSError):
            code = None
            body = ""
        if code is not None:
            if up_s is None:
                up_s = round(now() - t0, 2)
            if not statuses or statuses[-1]["code"] != code:
                statuses.append({"t": round(now() - t0, 2), "code": code, "body": body[:200]})
            if code == 200:
                return {"up_s": up_s, "ready_s": round(now() - t0, 2), "statuses": statuses}
        time.sleep(0.1)
    return {"up_s": up_s, "ready_s": None, "statuses": statuses, "timeout": True}


def chat(base, prompt, max_tokens):
    body = {
        "messages": [{"role": "user", "content": prompt}],
        "stream": True,
        "max_tokens": max_tokens,
        "temperature": 0.7,
        "top_p": 0.8,
        "top_k": 20,
        "chat_template_kwargs": {"enable_thinking": False},
    }
    req = urllib.request.Request(
        base + "/v1/chat/completions",
        data=json.dumps(body).encode(),
        headers={"Content-Type": "application/json"},
    )
    t0 = time.perf_counter()
    first_any = None
    first_content = None
    timings = None
    chars = 0
    with urllib.request.urlopen(req, timeout=600) as r:
        for raw in r:
            line = raw.decode("utf-8", "replace").strip()
            if not line.startswith("data: "):
                continue
            data = line[6:]
            if data == "[DONE]":
                break
            ev = json.loads(data)
            if "timings" in ev:
                timings = ev["timings"]
            for ch in ev.get("choices", []):
                d = ch.get("delta", {})
                if d.get("reasoning_content") or d.get("content"):
                    if first_any is None:
                        first_any = time.perf_counter() - t0
                if d.get("content"):
                    if first_content is None:
                        first_content = time.perf_counter() - t0
                    chars += len(d["content"])
    total = time.perf_counter() - t0
    out = {
        "ttft_s": round(first_any, 3) if first_any is not None else None,
        "first_content_s": round(first_content, 3) if first_content is not None else None,
        "total_s": round(total, 3),
        "content_chars": chars,
    }
    if timings:
        out["prompt_tokens"] = timings.get("prompt_n")
        out["prompt_tok_s"] = round(timings.get("prompt_per_second", 0), 1)
        out["gen_tokens"] = timings.get("predicted_n")
        out["gen_tok_s"] = round(timings.get("predicted_per_second", 0), 1)
    return out


def manifest_model(stick):
    with open(os.path.join(stick, "models", "manifest.json")) as f:
        m = json.load(f)
    for e in m.get("models", []):
        if e.get("tier") == "standard":
            return e["file"]
    return m["models"][0]["file"]


def manifest_ctx(stick, file_name):
    try:
        with open(os.path.join(stick, "models", "manifest.json")) as f:
            m = json.load(f)
        for e in m.get("models", []):
            if e.get("file") == file_name:
                return int(e.get("context_length", 8192))
    except (OSError, ValueError, KeyError):
        pass
    return 8192


def main(argv):
    if not argv:
        print(__doc__)
        return 2
    cmd = argv[0]
    if cmd == "now":
        print(f"{now():.3f}")
    elif cmd == "evict":
        print(evict(argv[1]))
    elif cmd == "readspeed":
        print(json.dumps(readspeed(argv[1])))
    elif cmd == "wait-health":
        print(json.dumps(wait_health(argv[1], float(argv[2]))))
    elif cmd == "chat":
        print(json.dumps(chat(argv[1], argv[2], int(argv[3]))))
    elif cmd == "manifest-ctx":
        print(manifest_ctx(argv[1], argv[2]))
    elif cmd == "manifest-model":
        print(manifest_model(argv[1]))
    else:
        print(__doc__)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
