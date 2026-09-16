#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Score an Explore replay: the same briefs answered by several model arms.

Reports are read where they were produced: the Claude arms' handback
messages in the replay session's subagent transcripts (`--transcripts`,
matched on the description "replay NN <arm>"), and the local arm's final
assistant text in Pi's `--mode json` streams (`--local-dir`, `qwen-NN.jsonl`).
Every line anchor is checked against `--root` (the tree the arms searched).
An anchor is `path:N`, or `LN` attributed to the nearest path named in the
300 chars before it:

- resolves: the path is tracked and exists inside the selected tree (absolute checkout prefixes stripped; a bare or
  partial path resolves when exactly one tracked file ends with it, else to
  the last full path the report named with that ending) and the
  line is within the file;
- named: the nearest backticked non-path token (case-insensitive) in the 120 chars before the
  anchor occurs on lines N-2..N+2 (only anchors with such a token are judged).

Recall per arm = distinct existing files the report names (anchored or not) /
the union over all arms for that brief. Turns, tokens and API-$ come from the
same transcripts, and seconds from their first-to-last timestamps (the Claude
arms ran three at a time; the local arm ran all briefs at once on one GPU, so
its seconds include that contention). The local arm is priced at $0 API.
Prints aggregates only.
"""

import argparse
import glob
import json
import os
import re
import subprocess
import sys
from collections import defaultdict
from datetime import datetime

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from measure import measure_file  # noqa: E402

PATH = re.compile(r"[\w./-]*[\w-]\.[A-Za-z]\w*")
ANCHOR = re.compile(r"([\w./-]+\.\w+):(\d+)|\bL(\d+)\b")
TICK = re.compile(r"`([^`\s]{3,})`")
PREFIXES = (
    "/Users/dustin/workspace/proxenos/.claude/worktrees/context-footprint/",
    "/Users/dustin/workspace/proxenos/",
    "/workspace/",
)
CLAUDE_ARMS = ("haiku", "sonnet", "opus")
ARMS = ("qwen",) + CLAUDE_ARMS


def tracked(root):
    out = subprocess.run(["git", "-C", root, "ls-files"], capture_output=True,
                         text=True, check=True).stdout.split("\n")
    return [p for p in out if p]


def resolve(path, root, files, context=""):
    root = os.path.realpath(root)
    for pre in PREFIXES:
        if path.startswith(pre):
            path = path[len(pre):]
            break
    if os.path.isabs(path):
        path = os.path.relpath(os.path.realpath(path), root)
    path = os.path.normpath(path)
    # A report cannot inflate recall with scratch files, ../ paths, or a
    # symlink into an unrelated tree. Every accepted path is tracked here.
    if path == ".." or path.startswith("../"):
        return None
    def present(rel):
        full = os.path.realpath(os.path.join(root, rel))
        return os.path.commonpath([root, full]) == root and os.path.isfile(full)
    if path in files and present(path):
        return path
    hits = [f for f in files if f.endswith("/" + path) and present(f)]
    if len(hits) == 1:
        return hits[0]
    for m in reversed(list(PATH.finditer(context))):
        full = resolve(m.group(0), root, files) if m.group(0) != path else None
        if full in hits:
            return full
    return None


def lines_of(root, path, cache):
    if path not in cache:
        with open(os.path.join(root, path), errors="ignore") as fh:
            cache[path] = fh.read().splitlines()
    return cache[path]


def score_text(text, root, files, cache):
    total = ok = judged = named = 0
    named_files = {p for p in (resolve(m.group(0), root, files)
                               for m in PATH.finditer(text)) if p}
    for m in ANCHOR.finditer(text):
        if m.group(1):
            path = resolve(m.group(1), root, files, text[:m.start()])
            n = int(m.group(2))
        else:
            before = [resolve(p.group(0), root, files)
                      for p in PATH.finditer(text[max(0, m.start() - 300):m.start()])]
            before = [p for p in before if p]
            if not before:
                continue
            path, n = before[-1], int(m.group(3))
        total += 1
        if path is None:
            continue
        body = lines_of(root, path, cache)
        if not 1 <= n <= len(body):
            continue
        ok += 1
        ticks = [t for t in TICK.findall(text[max(0, m.start() - 120):m.start()])
                 if not resolve(re.sub(r":\d+(?:[-–]\d+)?$", "", t), root, files)
                 and not re.fullmatch(r"L\d+(?:[-–]\d+)?", t)]
        if not ticks:
            continue
        judged += 1
        window = "\n".join(body[max(0, n - 3):n + 2])
        if ticks[-1].strip("()").lower() in window.lower():
            named += 1
    return dict(total=total, resolve=ok, judged=judged, named=named, cited=named_files)


def handback(path):
    """The report a subagent handed back ("" while it runs), and its seconds."""
    text = ""
    stamps = []
    with open(path, errors="ignore") as fh:
        for line in fh:
            try:
                d = json.loads(line)
            except ValueError:
                continue
            if d.get("timestamp"):
                stamps.append(datetime.fromisoformat(d["timestamp"].replace("Z", "+00:00")))
            if d.get("type") != "assistant":
                continue
            for c in (d.get("message") or {}).get("content", []):
                if c.get("type") == "tool_use" and c.get("name") == "SubagentHandback":
                    text = (c.get("input") or {}).get("message", "")
    secs = round((max(stamps) - min(stamps)).total_seconds()) if stamps else None
    return text, secs


def claude_arms(transcripts):
    arms = {}
    for meta in glob.glob(os.path.join(transcripts, "*", "subagents", "*.meta.json")):
        with open(meta) as fh:
            desc = json.load(fh).get("description", "")
        m = re.match(r"replay (\d+) (\w+)$", desc)
        if not m:
            continue
        path = meta[: -len(".meta.json")] + ".jsonl"
        text, secs = handback(path)
        if not text:
            continue  # still running: no report handed back yet
        usage = measure_file(path, per_line=False) or {}
        usage["secs"] = secs
        arms[(m.group(1), m.group(2))] = (text, usage)
    return arms


def local_arm(local_dir):
    arms = {}
    for stream in glob.glob(os.path.join(local_dir, "qwen-*.jsonl")):
        nn = os.path.basename(stream)[len("qwen-"):-len(".jsonl")]
        turns, text, error = 0, "", None
        with open(stream, errors="ignore") as fh:
            for line in fh:
                try:
                    d = json.loads(line)
                except ValueError:
                    continue
                msg = d.get("message") or {}
                if d.get("type") != "message_end" or msg.get("role") != "assistant":
                    continue
                turns += 1
                error = msg.get("errorMessage")
                parts = [c.get("text", "") for c in msg.get("content", [])
                         if c.get("type") == "text"]
                if any(p.strip() for p in parts):
                    text = "".join(parts)
        secs = None
        try:
            with open(stream[: -len(".jsonl")] + ".time") as fh:
                secs = int(re.search(r"secs=(\d+)", fh.read()).group(1))
        except (OSError, AttributeError):
            pass
        arms[nn] = (text, dict(turns=turns, secs=secs, error=bool(error)))
    return arms


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--root", default=".")
    ap.add_argument("--transcripts", required=True)
    ap.add_argument("--local-dir")
    a = ap.parse_args()

    files = tracked(a.root)
    cache = {}
    reports = defaultdict(dict)
    for (nn, arm), (text, usage) in claude_arms(a.transcripts).items():
        reports[nn][arm] = (text, usage)
    for nn, (text, usage) in (local_arm(a.local_dir) if a.local_dir else {}).items():
        reports[nn]["qwen"] = (text, usage)

    fmt = "| {} | {} | {} | {} | {} | {} | {} | {} |"
    print(fmt.format("brief", "arm", "anchors resolve/named(judged)/total", "files named",
                     "recall", "turns", "tokens (M)", "API-$ · seconds"))
    print("|---" * 8 + "|")
    agg = defaultdict(lambda: defaultdict(float))
    for nn in sorted(reports):
        if not all(arm in reports[nn] for arm in CLAUDE_ARMS):
            continue  # recall is relative to the union: wait for every Claude arm
        scores = {arm: score_text(text, a.root, files, cache)
                  for arm, (text, _) in reports[nn].items()}
        union = set().union(*(s["cited"] for s in scores.values()))
        for arm in ARMS:
            if arm not in scores:
                continue
            s, u = scores[arm], reports[nn][arm][1]
            recall = len(s["cited"]) / len(union) if union else 0.0
            if arm == "qwen":
                toks, usd = "—", 0.0
                cost = f"$0 · {u.get('secs')} s" + (" (error)" if u.get("error") else "")
            else:
                toks = f"{u['raw'] / 1e6:.2f}" if "raw" in u else "?"
                usd = u.get("api", 0.0)
                cost = f"${usd:.2f} · {u.get('secs')} s"
            print(fmt.format(nn, arm,
                             f"{s['resolve']}/{s['named']}({s['judged']})/{s['total']}",
                             len(s["cited"]), f"{recall:.0%}", u.get("turns", "?"), toks, cost))
            g = agg[arm]
            g["briefs"] += 1
            for k in ("resolve", "total", "named", "judged"):
                g[k] += s[k]
            g["recall"] += recall
            g["usd"] += usd
            g["turns"] += u.get("turns", 0) or 0
            g["secs"] += u.get("secs") or 0
    print()
    print("| arm | briefs | mean recall | anchors resolving | named / judged | turns | API-$ "
          "| mean seconds |")
    print("|---|---|---|---|---|---|---|---|")
    for arm in ARMS:
        g = agg.get(arm)
        if g:
            print(f"| {arm} | {g['briefs']:.0f} | {g['recall'] / g['briefs']:.0%} | "
                  f"{g['resolve']:.0f}/{g['total']:.0f} | {g['named']:.0f}/{g['judged']:.0f} | "
                  f"{g['turns']:.0f} | ${g['usd']:.2f} | {g['secs'] / g['briefs']:.0f} |")


if __name__ == "__main__":
    main()
