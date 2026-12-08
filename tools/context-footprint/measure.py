#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Aggregate local Claude Code usage; never print prompts or message content.

Count final streaming usage once per API message across the selected project.
Startup dollars model one initial cache write and subsequent cache reads, not
actual cache expiry, compaction, or subscription billing. No data is written.
"""

import argparse
import json
import os
import re
import statistics
import subprocess
import sys
from collections import Counter, defaultdict
from datetime import datetime, timedelta, timezone
from pathlib import Path

# USD/MTok: input, 1-hour write, read, output. Five-minute writes = input * 1.25.
# https://platform.claude.com/docs/en/about-claude/pricing (2026-12-02)
PRICES = [
    ("fable-5-2", (8, 16, 0.2, 40)),
    ("fable-5-1", (10, 20, 0.25, 50)),
    ("fable-5", (10, 20, 1, 50)),
    ("opus-5-5", (4, 8, 0.2, 20)),
    ("opus-5", (5, 10, 0.5, 25)),
    ("opus-4-8", (5, 10, 0.5, 25)),
    ("sonnet-5-5", (2, 4, 0.1, 10)),
    ("sonnet-5", (2, 4, 0.2, 10)),
    ("haiku-5-5", (0.1, 0.2, 0.01, 0.5)),
    ("haiku-4-5", (1, 2, 0.1, 5)),
]
# A prompt over the threshold (input + cache writes + cache reads, per
# request) bills every category at the long card; exactly at it, the short one.
LONG_PROMPT = {"haiku-5-5": (100_000, (0.5, 1, 0.05, 2.5))}
ZERO = (0, 0, 0, 0)
CLAUDE_MD_CONTEXTS = ("main", "workflow-subagent", "general-purpose", "fork")
TOKENS_PER_BYTE = 18479 / 39991  # Opus 5 delta measured 2026-09-16
unknown_models = set()


def price(model, prompt=0):
    name = (model or "").removeprefix("claude-")
    for key, value in PRICES:
        if name == key or re.fullmatch(re.escape(key) + r"-\d{8}", name):
            threshold, long_card = LONG_PROMPT.get(key, (None, None))
            return long_card if threshold is not None and prompt > threshold else value
    unknown_models.add(model or "unknown")
    return ZERO


def git_path(flag):
    result = subprocess.run(["git", "rev-parse", "--path-format=absolute", flag],
                            capture_output=True, text=True)
    return result.stdout.strip() if result.returncode == 0 else None


def default_project():
    common = git_path("--git-common-dir")
    root = os.path.dirname(common) if common else os.getcwd()
    return os.path.join(os.path.expanduser("~/.claude/projects"),
                        os.path.abspath(root).replace("/", "-").replace(".", "-"))


def agent_type(path):
    if "subagents" not in Path(path).parts:
        return "main"
    try:
        with open(str(path)[:-len(".jsonl")] + ".meta.json") as fh:
            meta = json.load(fh)
        return meta.get("agentType") or "unknown"
    except (OSError, ValueError, AttributeError):
        return "unknown"  # usage, not the presence of a sidecar, identifies a transcript


def timestamp(value):
    try:
        dt = datetime.fromisoformat(value.replace("Z", "+00:00"))
        return dt.astimezone(timezone.utc) if dt.tzinfo else None
    except (AttributeError, TypeError, ValueError):
        return None


def records(path):
    """Internal records contain usage/metadata only, never content."""
    with open(path, errors="ignore") as fh:
        for line, raw in enumerate(fh):
            try:
                data = json.loads(raw)
            except ValueError:
                continue
            if not isinstance(data, dict) or data.get("type") != "assistant":
                continue
            msg = data.get("message") or {}
            if not isinstance(msg, dict) or msg.get("model") == "<synthetic>":
                continue
            usage = msg.get("usage")
            if not isinstance(usage, dict) or not usage:
                continue
            ident = msg.get("id")
            yield dict(key=("id", ident) if isinstance(ident, str) and ident else ("line", str(path), line),
                       path=str(path), line=line, stamp=timestamp(data.get("timestamp")),
                       model=msg.get("model"), usage=usage)


def ordered(record):
    return (record["stamp"] or datetime.min.replace(tzinfo=timezone.utc),
            record["path"], record["line"])


def deduplicate(items):
    """Latest usage wins; earliest occurrence owns the response and its time."""
    owners, last = {}, {}
    for item in items:
        key = item["key"]
        if key not in owners or ordered(item) < ordered(owners[key]):
            owners[key] = item
        if key not in last or ordered(item) > ordered(last[key]):
            last[key] = item
    for key, item in last.items():
        owner = owners[key]
        yield dict(item, path=owner["path"], line=owner["line"], stamp=owner["stamp"])


def usage_rows(path, per_line=False):
    items = list(records(path))
    for item in sorted(items if per_line else deduplicate(items), key=ordered):
        yield item["model"], item["usage"]


def cache_writes(usage, diagnostics):
    total = usage.get("cache_creation_input_tokens") or 0
    cache = usage.get("cache_creation") or {}
    five = cache.get("ephemeral_5m_input_tokens") or 0
    hour = cache.get("ephemeral_1h_input_tokens") or 0
    if five < 0 or hour < 0 or five + hour > total:
        diagnostics["invalid_cache_duration_records"] += 1
        return 0, total
    if five + hour < total:
        diagnostics["unknown_cache_duration_records"] += 1
        hour += total - five - hour  # explicitly marked one-hour fallback
    return five, hour


def aggregate(items, first, session, model, diagnostics):
    row = dict(first=first, session=session, model=model, turns=0, raw=0, out=0,
               api=0.0, startup=0.0, per_1k=0.0)
    for item in items:
        usage = item["usage"]
        i = usage.get("input_tokens") or 0
        w = usage.get("cache_creation_input_tokens") or 0
        r = usage.get("cache_read_input_tokens") or 0
        o = usage.get("output_tokens") or 0
        five, hour = cache_writes(usage, diagnostics)
        p = price(item["model"], i + w + r)
        row["api"] += (i * p[0] + five * p[0] * 1.25 + hour * p[1] + r * p[2] + o * p[3]) / 1e6
        # This is a marginal prefix model, independent of the prefix's size.
        # A first response uses its observed write-duration mix (one hour if
        # it wrote nothing); later responses model a read at their own price.
        weight = ((five * p[0] * 1.25 + hour * p[1]) / w if w else p[1]) if item.get("initial") else p[2]
        row["per_1k"] += weight / 1000
        row["startup"] += first * weight / 1e6
        row["turns"] += 1
        row["raw"] += i + w + r
        row["out"] += o
    return row


def input_size(item):
    return sum(item["usage"].get(k) or 0 for k in
               ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"))


def measure_file(path, per_line=False):
    """Scorer compatibility: all-time usage for one file, no window filtering."""
    items = list(records(path))
    items = sorted(items if per_line else deduplicate(items), key=ordered)
    if not items:
        return None
    items[0]["initial"] = True
    return aggregate(items, input_size(items[0]), str(path), items[0]["model"], Counter())


def collect(project, days, per_line=False, until=None, diagnostics=None):
    diagnostics = diagnostics if diagnostics is not None else Counter()
    until = until or datetime.now(timezone.utc)
    since = until - timedelta(days=days)
    items = []
    for path in sorted(Path(project).rglob("*.jsonl")):
        items.extend(records(path))
    if not per_line:
        before = len(items)
        items = list(deduplicate(items))
        diagnostics["duplicate_usage_lines_removed"] = before - len(items)
    items.sort(key=ordered)
    starts, buckets = {}, defaultdict(list)
    for item in items:
        session = item["path"]
        if session not in starts:
            starts[session] = input_size(item)
            item["initial"] = True
        if item["stamp"] is None:
            diagnostics["missing_timestamp_records"] += 1
            continue
        if since <= item["stamp"] < until:
            buckets[(session, item["model"])].append(item)
    rows = defaultdict(list)
    for (session, model), rs in buckets.items():
        kind = agent_type(session)
        if kind == "unknown":
            diagnostics["unknown_agent_records"] += len(rs)
        rows[kind].append(aggregate(rs, starts[session], session, model, diagnostics))
    return rows


def short_model(model):
    return (model or "?").removeprefix("claude-")


def p90(xs):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(round(0.9 * (len(xs) - 1))))]


def summarize(rows):
    sessions = {}
    turns = Counter()
    for row in rows:
        sessions[row["session"]] = row["first"]
        turns[row["session"]] += row["turns"]
    starts = list(sessions.values())
    return dict(n=len(sessions), start_med=statistics.median(starts), start_p90=p90(starts),
                start_mean=statistics.mean(starts), turns_med=statistics.median(turns.values()),
                **{key: sum(r[key] for r in rows) for key in ("turns", "raw", "out", "api", "startup")})


def sections(text):
    """Bytes per `##`/`###` section, in file order; each heading owns its lines up
    to the next `##`/`###` heading, so the sizes sum to the file's. Lines split at
    "\n" only, and a `##` line inside a ``` or ~~~ fence is not a heading. A fence
    closes only on a run of its own character at least as long as the opener."""
    out, name, size, seen, fence = [], "(before the first heading)", 0, Counter(), None
    for line in re.findall(r"[^\n]*\n|[^\n]+$", text):
        match, stripped = None, line.strip()
        if fence:
            if re.fullmatch(re.escape(fence[0]) + "{%d,}" % fence[1], stripped):
                fence = None
        elif (opener := re.match(r"(`{3,}|~{3,})(.*)", stripped)) and \
                not (opener.group(1)[0] == "`" and "`" in opener.group(2)):
            fence = (opener.group(1)[0], len(opener.group(1)))
        else:
            match = re.match(r"(#{2,3}) (.*?)\s*$", line)
        if match:
            out.append((name, size))
            heading = f"{match.group(1)} {match.group(2)}"
            seen[heading] += 1
            name, size = heading + (f" [{seen[heading]}]" if seen[heading] > 1 else ""), 0
        size += len(line.encode())
    out.append((name, size))
    return [(n, b) for n, b in out if b or n != "(before the first heading)"]


def growth(then_text, now_text):
    """Per-section (name, bytes then, bytes now): now's order, then sections gone since.
    Both sides count LF line endings: a CRLF checkout against the LF blob at a ref would
    otherwise grow every section by its line count."""
    then_text, now_text = then_text.replace("\r\n", "\n"), now_text.replace("\r\n", "\n")
    then, now = dict(sections(then_text)), sections(now_text)
    rows = [(n, then.get(n, 0), b) for n, b in now]
    names = {n for n, _ in now}
    return rows + [(n, b, 0) for n, b in sections(then_text) if n not in names]


def per_1k(rows):
    return {kind: sum(r["per_1k"] for r in rs) for kind, rs in rows.items()}


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--project", default=default_project())
    ap.add_argument("--days", type=int, default=30)
    ap.add_argument("--until", help="exclusive timestamp cutoff, ISO 8601 with timezone")
    ap.add_argument("--claude-md", action="store_true")
    ap.add_argument("--since", metavar="REF", help="with --claude-md: bytes per section now and at REF")
    ap.add_argument("--per-line", action="store_true", help="diagnostic: disable usage deduplication")
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args()
    if args.since is not None and not args.claude_md:
        ap.error("--since requires --claude-md")
    if args.since is not None and (not args.since or args.since.startswith("-")):
        ap.error("--since needs a ref that is not empty and does not start with '-'")
    if args.days <= 0:
        ap.error("--days must be positive")
    until = timestamp(args.until) if args.until else datetime.now(timezone.utc)
    if until is None:
        ap.error("--until requires an ISO 8601 timestamp with timezone")
    if not os.path.isdir(args.project):
        ap.error("no transcript directory; supply --project")
    diagnostics = Counter()
    unknown_models.clear()
    rows = collect(args.project, args.days, args.per_line, until, diagnostics)
    if not rows:
        ap.error("no dated API usage in the selected window")
    rates = {k: v * 30 / args.days for k, v in per_1k(rows).items()}
    partial = bool(unknown_models or any(v for k, v in diagnostics.items() if k != "duplicate_usage_lines_removed"))
    metadata = dict(days=args.days, until=until.isoformat(), per_line=args.per_line,
                    incomplete=partial, unknown_models=sorted(unknown_models), diagnostics=dict(diagnostics))
    if args.claude_md:
        path = os.path.join(git_path("--show-toplevel") or os.getcwd(), "CLAUDE.md")
        size = os.path.getsize(path)
        tokens = size * TOKENS_PER_BYTE
        rate = sum(rates.get(c, 0) for c in CLAUDE_MD_CONTEXTS)
        result = dict(**metadata, bytes=size, tokens=round(tokens), usd_per_1k_month=rate,
                      usd_month=tokens / 1000 * rate)
        if args.since is not None:
            then = subprocess.run(["git", "show", f"{args.since}:CLAUDE.md"], capture_output=True)
            if then.returncode != 0:
                lines = [x.strip() for x in then.stderr.decode(errors="replace").splitlines() if x.strip()]
                cause = next((x for x in lines if x.startswith(("fatal:", "error:"))), None)
                cause = cause or (lines[0] if lines else f"exit {then.returncode}")
                ap.error(f"--since: git show {args.since}:CLAUDE.md failed: {cause}")
            with open(path, "rb") as f:
                now_bytes = f.read()
            try:
                rows_since = growth(then.stdout.decode("utf-8"), now_bytes.decode("utf-8"))
            except UnicodeDecodeError as err:
                ap.error(f"--since: CLAUDE.md is not UTF-8 ({err})")
            result["since"] = dict(ref=args.since, sections=[dict(section=n, then=a, now=b, delta=b - a)
                                                            for n, a, b in rows_since])
        if args.json:
            print(json.dumps(result, indent=2))
        else:
            print(f"CLAUDE.md: {size:,} B ≈ {tokens / 1000:.1f}k tokens × "
                  f"${rate:.2f}/1k/month ≈ ${result['usd_month']:.0f}/month (modeled API-list startup)")
            if args.since is not None:
                print(f"since {args.since}:{'then':>9} {'now':>9} {'delta':>9}  section")
                for n, a, b in rows_since:
                    print(f"{'':>{len(args.since) + 7}}{a:9,} {b:9,} {b - a:+9,}  {n}")
                then_total, now_total = sum(r[1] for r in rows_since), sum(r[2] for r in rows_since)
                print(f"{'':>{len(args.since) + 7}}{then_total:9,} {now_total:9,} {now_total - then_total:+9,}  TOTAL")
    else:
        groups = defaultdict(list)
        for kind, rs in rows.items():
            for row in rs:
                groups[(kind, short_model(row["model"]))].append(row)
        table = sorted(((key, summarize(rs)) for key, rs in groups.items()), key=lambda kv: -kv[1]["api"])
        total = summarize([r for rs in rows.values() for r in rs])
        if args.json:
            print(json.dumps(dict(**metadata, groups=[dict(agent=a, model=m, **s) for (a, m), s in table],
                                  by_agent={k: summarize(rs) for k, rs in rows.items()}, total=total,
                                  usd_per_1k_startup_month=rates), indent=2))
        else:
            print(f"window: {args.days} d ending {until.isoformat()}; counting: {'per line' if args.per_line else 'per API message'}")
            print("agent              model                n  start med  start p90   turns  turn med   raw in (M)     API-$ startup-$ output (M)")
            for (kind, model), s in table:
                print(f"{kind:<18} {model:<20} {s['n']:3} {s['start_med']/1000:8.1f}k {s['start_p90']/1000:8.1f}k {s['turns']:7,} {s['turns_med']:9.1f} {s['raw']/1e6:12.3f} {s['api']:9.2f} {s['startup']:9.2f} {s['out']/1e6:10.3f}")
            print(f"TOTAL: {total['n']} transcripts; {total['turns']:,} turns; {total['raw']/1e6:.3f}M input; "
                  f"{total['out']/1e6:.3f}M output; ${total['api']:.2f} API; ${total['startup']:.2f} modeled startup")
            print("Model rows may share a transcript; TOTAL counts it once. Startup samples are original first turns.")
            for kind, rs in sorted(rows.items()):
                s = summarize(rs)
                share = s['api'] / total['api'] * 100 if total['api'] else 0
                print(f"  {kind}: ${s['api']:.2f} ({share:.1f}%); ${rates[kind]:.3f}/month per 1k startup tokens")
    if not args.json and partial:
        print("INCOMPLETE: missing metadata/prices affect totals or projections; "
              + json.dumps(dict(unknown_models=sorted(unknown_models), diagnostics=dict(diagnostics)), sort_keys=True))


if __name__ == "__main__":
    main()
