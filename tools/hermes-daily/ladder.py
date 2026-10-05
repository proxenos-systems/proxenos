#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# In-guest load and discriminator driver for the Hermes daily prove-out.
# Runs on any Python 3 (the Hermes venv's in the AVF guest), stdlib only,
# against the sandbox's brokered OpenAI endpoint ($OPENAI_BASE_URL).
#
#   ladder.py d1 [reps]                       streaming tool-call discriminator (#72901)
#   ladder.py rung <C> <shape> <max_tokens> [reps]
#                                             C concurrent streaming requests per rep
#
# Shapes: short = ~1K unique input tokens; agent = a ~12K prefix shared by
# every request (the tool-schema/system-prompt shape of parallel children,
# so prefix caching is exercised as Hermes would) + ~4K unique tokens.
# Output length is pinned with vLLM's `ignore_eos`, so tok/s compares across
# rungs. One JSON line per request plus one summary line per rep.
import http.client
import json
import os
import random
import sys
import threading
import time
import urllib.parse

BASE = urllib.parse.urlparse(os.environ.get("OPENAI_BASE_URL", "http://127.0.0.1:52002/v1"))
MODEL = os.environ.get("OPENAI_MODEL", "qwen3.8-flash-next-vllm")
WORDS = ("alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike "
         "november oscar papa quebec romeo sierra tango uniform victor whiskey xray").split()


def filler(n_words, seed):
    rng = random.Random(seed)
    return " ".join(rng.choice(WORDS) for _ in range(n_words))


SHARED_PREFIX = filler(9000, "shared-prefix")  # ~12K tokens


def body_for(shape, max_tokens, uid):
    if shape == "short":
        user = filler(750, uid) + "\nSummarize the above in one long paragraph."
        msgs = [{"role": "user", "content": user}]
    else:
        msgs = [{"role": "system", "content": "Reference material:\n" + SHARED_PREFIX},
                {"role": "user", "content": filler(3000, uid) + "\nSummarize the above in one long paragraph."}]
    return {"model": MODEL, "stream": True, "max_tokens": max_tokens, "ignore_eos": True,
            "stream_options": {"include_usage": True},
            "chat_template_kwargs": {"enable_thinking": False}, "messages": msgs}


def stream_one(body, timeout=600):
    t0 = time.time()
    rec = {"ttft_s": None, "completion_tokens": None, "status": None}
    try:
        c = http.client.HTTPConnection(BASE.hostname, BASE.port, timeout=timeout)
        c.request("POST", BASE.path.rstrip("/") + "/chat/completions", json.dumps(body),
                  {"content-type": "application/json"})
        r = c.getresponse()
        rec["status"] = r.status
        if r.status != 200:
            rec["body"] = r.read()[:300].decode("utf-8", "replace")
            c.close()
            rec["wall_s"] = round(time.time() - t0, 3)
            return rec
        buf, chunks = b"", 0
        while True:
            data = r.read1(65536)
            if not data:
                break
            buf += data
            while b"\n\n" in buf:
                ev, buf = buf.split(b"\n\n", 1)
                for line in ev.split(b"\n"):
                    if not line.startswith(b"data:"):
                        continue
                    payload = line[5:].strip()
                    if payload == b"[DONE]":
                        continue
                    j = json.loads(payload)
                    if j.get("usage"):
                        rec["completion_tokens"] = j["usage"].get("completion_tokens")
                        rec["prompt_tokens"] = j["usage"].get("prompt_tokens")
                    for ch in j.get("choices", []):
                        d = ch.get("delta", {})
                        if d.get("content") or d.get("reasoning_content") or d.get("reasoning"):
                            chunks += 1
                            if rec["ttft_s"] is None:
                                rec["ttft_s"] = round(time.time() - t0, 3)
        c.close()
        rec["chunks"] = chunks
    except Exception as e:
        rec["error"] = repr(e)
    rec["wall_s"] = round(time.time() - t0, 3)
    return rec


def rung(c, shape, max_tokens, reps):
    for rep in range(reps):
        results = [None] * c
        def run(i):
            results[i] = stream_one(body_for(shape, max_tokens, f"{shape}-{c}-{rep}-{i}-{time.time_ns()}"))
        threads = [threading.Thread(target=run, args=(i,)) for i in range(c)]
        t0 = time.time()
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        wall = time.time() - t0
        for i, r in enumerate(results):
            print(json.dumps({"kind": "req", "c": c, "shape": shape, "rep": rep, "i": i, **r}), flush=True)
        ok = [r for r in results if r.get("status") == 200 and r.get("completion_tokens")]
        ttfts = sorted(r["ttft_s"] for r in ok if r.get("ttft_s") is not None)
        toks = sum(r["completion_tokens"] for r in ok)
        pct = lambda p: ttfts[min(len(ttfts) - 1, int(p * len(ttfts)))] if ttfts else None
        print(json.dumps({"kind": "rep", "c": c, "shape": shape, "rep": rep, "max_tokens": max_tokens,
                          "ok": len(ok), "status_counts": _counts(r.get("status") for r in results),
                          "errors": sum(1 for r in results if "error" in r),
                          "wall_s": round(wall, 3), "agg_tok_s": round(toks / wall, 1) if wall else None,
                          "ttft_p50": pct(0.5), "ttft_p95": pct(0.95)}), flush=True)


def _counts(it):
    out = {}
    for x in it:
        out[str(x)] = out.get(str(x), 0) + 1
    return out


TOOLS = [
    {"type": "function", "function": {
        "name": "get_weather", "description": "Get the current weather for a city.",
        "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}},
    {"type": "function", "function": {
        "name": "read_file", "description": "Read a file from the workspace.",
        "parameters": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}}},
]
PROMPTS = {"one": "What's the weather in Seattle right now? Use the tool.",
           "two": "Do both at once: get the weather in Paris, and read the file src/main.rs. Call both tools."}
CALL_SHAPED = ("<tool_call>", "<function=", "</function>", "<parameter=")


def d1_one(prompt_key, thinking):
    body = {"model": MODEL, "stream": True, "max_tokens": 2048, "tools": TOOLS, "tool_choice": "auto",
            "messages": [{"role": "user", "content": PROMPTS[prompt_key]}]}
    if not thinking:
        body["chat_template_kwargs"] = {"enable_thinking": False}
    c = http.client.HTTPConnection(BASE.hostname, BASE.port, timeout=300)
    c.request("POST", BASE.path.rstrip("/") + "/chat/completions", json.dumps(body),
              {"content-type": "application/json"})
    r = c.getresponse()
    rec = {"kind": "d1", "prompt": prompt_key, "thinking": thinking, "status": r.status}
    if r.status != 200:
        rec["body"] = r.read()[:300].decode("utf-8", "replace")
        return rec
    content, calls, finish, buf = [], {}, None, b""
    while True:
        data = r.read1(65536)
        if not data:
            break
        buf += data
        while b"\n\n" in buf:
            ev, buf = buf.split(b"\n\n", 1)
            for line in ev.split(b"\n"):
                if line.startswith(b"data:") and line[5:].strip() != b"[DONE]":
                    j = json.loads(line[5:].strip())
                    for ch in j.get("choices", []):
                        d = ch.get("delta", {})
                        if d.get("content"):
                            content.append(d["content"])
                        for tc in d.get("tool_calls") or []:
                            e = calls.setdefault(tc.get("index", 0), {"name": "", "args": ""})
                            fn = tc.get("function") or {}
                            e["name"] += fn.get("name") or ""
                            e["args"] += fn.get("arguments") or ""
                        finish = ch.get("finish_reason") or finish
    text = "".join(content)
    want = 1 if prompt_key == "one" else 2
    leak = any(s in text for s in CALL_SHAPED)
    rec.update({"finish": finish, "calls": [v["name"] for v in calls.values()], "content_len": len(text),
                "verdict": "LEAK" if leak else "PASS" if finish == "tool_calls" and len(calls) >= want
                else "PARTIAL" if calls else "NOCALL"})
    return rec


if __name__ == "__main__":
    cmd = sys.argv[1]
    if cmd == "d1":
        reps = int(sys.argv[2]) if len(sys.argv) > 2 else 3
        for thinking in (True, False):
            for pk in ("one", "two"):
                for _ in range(reps):
                    print(json.dumps(d1_one(pk, thinking)), flush=True)
    elif cmd == "rung":
        rung(int(sys.argv[2]), sys.argv[3], int(sys.argv[4]), int(sys.argv[5]) if len(sys.argv) > 5 else 1)
    else:
        sys.exit(f"unknown command {cmd}")
