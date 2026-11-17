#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Owed t9/52's (c) arms: replay a review session's logged messages through a
# given report.py's credited_headers, and print counts, the credited set and,
# for each Read part, its first uncovered line NUMBER only (no diff text, no
# model prose), so the output can live in a public tree.
#
# Usage: replay_counts.py <report.py> <msgs.json> <git dir> <base> <sha> <workspace> <pr>
import importlib.util, json, os, sys

rp, mfile, gitdir, base, sha, ws, pr = sys.argv[1:8]
spec = importlib.util.spec_from_file_location("report", rp)
R = importlib.util.module_from_spec(spec)
spec.loader.exec_module(R)
msgs = json.load(open(mfile))
parts = R.pinned_parts(gitdir, base, sha)
texts = {f: t for _, ps in parts for f, t in ps}
seen = R.credited_headers(msgs, ws, pr, parts)
print(f"range {base[:8]}..{sha[:8]}: {len(parts)} paths, {len(texts)} parts; credited {len(seen)}")
for name in sorted(seen):
    print(f"  credited: {name}")
diff_dir = os.path.normpath(os.path.join(ws, R.DIFF_DIR))
uses, got = {}, {}
for m in msgs:
    blocks = (m.get("message") or {}).get("content") if isinstance(m.get("message"), dict) else None
    for b in blocks if isinstance(blocks, list) else []:
        if not isinstance(b, dict):
            continue
        if b.get("type") == "tool_use":
            uses[b.get("id")] = b
        if b.get("type") != "tool_result" or b.get("is_error"):
            continue
        u = uses.get(b.get("tool_use_id")) or {}
        path = (u.get("input") or {}).get("file_path")
        if u.get("name") != "Read" or not isinstance(path, str):
            continue
        key = os.path.normpath(os.path.join(ws, path))
        if os.path.dirname(key) != diff_dir:
            continue
        c = b.get("content")
        body = c if isinstance(c, str) else "\n".join(x.get("text", "") for x in c if isinstance(x, dict))
        R.read_lines(body, got.setdefault(os.path.basename(key), {}))
for f in sorted(got):
    if f not in texts:
        print(f"  read {f}: not a part of this range")
        continue
    n = len(texts[f].split("\n")) - (1 if texts[f].endswith("\n") else 0)
    miss = [k for k, line in enumerate(texts[f].split("\n")[:n], 1) if line.rstrip("\r") not in got[f].get(k, ())]
    print(f"  read {f}: {n} lines; uncovered {len(miss)}" + (f", first uncovered line {miss[0]}" if miss else ""))
