#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Context-footprint instrument: aggregate Claude Code transcript usage.

Reads the local transcript store for this project and prints per-context
aggregates (counts, token sums, API-list-price equivalents). Prints numbers
only -- never a prompt, a path, or message text. Writes nothing.

One API response is logged as several transcript lines (one per content
block) sharing `message.id`; the input-side usage repeats on each line and
`output_tokens` grows to its final value. Usage is therefore counted once per
message id, from its last line. `--per-line` reproduces the naive per-line
sum (the weighting the 2026-09 plan's baseline used) for comparison.
"""

import argparse
import json
import os
import statistics
import subprocess
import sys
from collections import defaultdict

# $ per million tokens: (input, 1-h cache write, cache read, output).
PRICES = [
    ("fable-5-1", (10, 20, 0.25, 50)),
    ("fable-5", (10, 20, 0.25, 50)),
    ("opus-5", (5, 10, 0.5, 25)),
    ("sonnet-5", (2, 4, 0.2, 10)),
    ("haiku-4-5", (1, 2, 0.1, 5)),
]
ZERO = (0, 0, 0, 0)
# Contexts that load CLAUDE.md at startup (Explore and Plan omit it).
CLAUDE_MD_CONTEXTS = ("main", "workflow-subagent", "general-purpose", "fork")
# Measured 2026-09-16 on Opus 5: a main session's first turn is 18,479 tokens
# larger with the 39,991-byte CLAUDE.md than without it.
TOKENS_PER_BYTE = 18479 / 39991

unknown_models = set()


def price(model):
    for key, p in PRICES:
        if model and key in model:
            return p
    if model and model != "<synthetic>":
        unknown_models.add(model)
    return ZERO


def default_project():
    return os.path.join(
        os.path.expanduser("~/.claude/projects"),
        os.path.abspath(os.getcwd()).replace("/", "-").replace(".", "-"),
    )


def agent_type(path):
    if "/subagents/" not in path:
        return "main"
    meta = path[: -len(".jsonl")] + ".meta.json"
    try:
        with open(meta) as fh:
            return json.load(fh).get("agentType") or "unknown"
    except (OSError, ValueError):
        return None  # workflow journals etc. -- not an agent transcript


def usage_rows(path, per_line):
    """Yield (model, usage) once per API message (or per line)."""
    last = {}
    order = []
    with open(path, errors="ignore") as fh:
        for n, line in enumerate(fh):
            try:
                d = json.loads(line)
            except ValueError:
                continue
            if d.get("type") != "assistant":
                continue
            msg = d.get("message") or {}
            u = msg.get("usage")
            if not u:
                continue
            key = n if per_line else (msg.get("id") or n)
            if key not in last:
                order.append(key)
            last[key] = (msg.get("model"), u)
    for key in order:
        yield last[key]


def measure_file(path, per_line):
    first = model = None
    turns = raw = out = 0
    api = 0.0
    for m, u in usage_rows(path, per_line):
        i = u.get("input_tokens") or 0
        w = u.get("cache_creation_input_tokens") or 0
        r = u.get("cache_read_input_tokens") or 0
        o = u.get("output_tokens") or 0
        if first is None:
            first, model = i + w + r, m
        p = price(m)
        api += (i * p[0] + w * p[1] + r * p[2] + o * p[3]) / 1e6
        turns += 1
        raw += i + w + r
        out += o
    if first is None:
        return None
    p = price(model)
    startup = first * (p[1] + p[2] * (turns - 1)) / 1e6
    return dict(first=first, model=model, turns=turns, raw=raw, out=out,
                api=api, startup=startup)


def short_model(m):
    return (m or "?").replace("claude-", "")


def p90(xs):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(round(0.9 * (len(xs) - 1))))]


def summarize(rows):
    return dict(
        n=len(rows),
        start_med=statistics.median(r["first"] for r in rows),
        start_p90=p90([r["first"] for r in rows]),
        start_mean=statistics.mean(r["first"] for r in rows),
        turns=sum(r["turns"] for r in rows),
        turns_med=statistics.median(r["turns"] for r in rows),
        raw=sum(r["raw"] for r in rows),
        api=sum(r["api"] for r in rows),
        startup=sum(r["startup"] for r in rows),
        out=sum(r["out"] for r in rows),
    )


def collect(project, days, per_line):
    found = subprocess.run(
        ["find", project, "-name", "*.jsonl", "-mtime", f"-{days}"],
        capture_output=True, text=True, check=True,
    ).stdout.split("\n")
    rows = defaultdict(list)
    for path in filter(None, found):
        kind = agent_type(path)
        if kind is None:
            continue
        r = measure_file(path, per_line)
        if r is not None:
            rows[kind].append(r)
    return rows


def per_1k(rows):
    """Startup-$ per month per 1k startup tokens, per agent type."""
    out = {}
    for kind, rs in rows.items():
        s = summarize(rs)
        out[kind] = s["startup"] / (s["start_mean"] / 1000) if s["start_mean"] else 0.0
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--project", default=default_project())
    ap.add_argument("--days", type=int, default=30)
    ap.add_argument("--claude-md", action="store_true",
                    help="print CLAUDE.md size and monthly startup cost, then exit")
    ap.add_argument("--per-line", action="store_true",
                    help="count every transcript line (reproduces the plan's baseline)")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args()

    if not os.path.isdir(a.project):
        sys.exit(f"no transcript directory for this checkout (--project): {a.project}")
    rows = collect(a.project, a.days, a.per_line)
    k = per_1k(rows)
    scale = 30 / a.days  # per-1k figures are per month

    if a.claude_md:
        size = os.path.getsize("CLAUDE.md")
        tokens = size * TOKENS_PER_BYTE
        rate = sum(k.get(c, 0) for c in CLAUDE_MD_CONTEXTS) * scale
        line = dict(bytes=size, tokens=round(tokens), usd_per_1k_month=round(rate, 2),
                    usd_month=round(tokens / 1000 * rate))
        if a.json:
            print(json.dumps(line))
        else:
            print(f"CLAUDE.md: {size:,} B ≈ {tokens / 1000:.1f}k tokens × "
                  f"${rate:.2f}/1k/month ≈ ${line['usd_month']:,}/month (API-list weighting)")
        return

    groups = defaultdict(list)
    for kind, rs in rows.items():
        for r in rs:
            groups[(kind, short_model(r["model"]))].append(r)
    table = sorted(((key, summarize(rs)) for key, rs in groups.items()),
                   key=lambda kv: -kv[1]["api"])
    allrows = [r for rs in rows.values() for r in rs]
    total = summarize(allrows) if allrows else None

    if a.json:
        print(json.dumps(dict(
            days=a.days, per_line=a.per_line,
            groups=[dict(agent=k0, model=k1, **s) for (k0, k1), s in table],
            total=total, usd_per_1k_startup_month={x: v * scale for x, v in k.items()},
            unknown_models=sorted(unknown_models)), indent=1))
        return

    print(f"window: {a.days} d; counting: {'per line' if a.per_line else 'per API message'}")
    hdr = ("agent", "model", "n", "start med", "start p90", "turns", "turns med",
           "raw in (M)", "API-$", "startup-$", "output (M)")
    fmt = "{:<18} {:<16} {:>4} {:>9} {:>9} {:>7} {:>9} {:>10} {:>9} {:>9} {:>10}"
    print(fmt.format(*hdr))
    for (kind, model), s in table:
        print(fmt.format(kind, model, s["n"], f"{s['start_med'] / 1000:.1f}k",
                         f"{s['start_p90'] / 1000:.1f}k", f"{s['turns']:,}",
                         f"{s['turns_med']:.0f}", f"{s['raw'] / 1e6:,.0f}",
                         f"${s['api']:,.0f}", f"${s['startup']:,.0f}",
                         f"{s['out'] / 1e6:.1f}"))
    if total:
        print(fmt.format("TOTAL", "", total["n"], "", "", f"{total['turns']:,}", "",
                         f"{total['raw'] / 1e6:,.0f}", f"${total['api']:,.0f}",
                         f"${total['startup']:,.0f}", f"{total['out'] / 1e6:.1f}"))
    print()
    print("by agent type: API-$ (share) · startup-$ · $/month per 1k startup tokens")
    for kind, rs in sorted(rows.items(), key=lambda kv: -summarize(kv[1])["api"]):
        s = summarize(rs)
        share = s["api"] / total["api"] * 100 if total["api"] else 0
        print(f"  {kind:<18} ${s['api']:>8,.0f} ({share:4.1f} %)  ${s['startup']:>6,.0f}"
              f"  ${k[kind] * scale:6.2f}")
    if unknown_models:
        print(f"\n* priced at $0 (unknown model ids): {', '.join(sorted(unknown_models))}")


if __name__ == "__main__":
    main()
