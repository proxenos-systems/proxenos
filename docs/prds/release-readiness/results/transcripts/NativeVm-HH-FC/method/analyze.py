#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Parse a nativevm-hh hh.log into per-(workload, arm) distributions + correctness lines."""
import re, sys, statistics as st
from collections import defaultdict
rows = defaultdict(list); bad = defaultdict(int); other = []
for line in open(sys.argv[1]):
    m = re.search(r"\bHH arm=(\S+) rep=(\S+) (?:w=(\S+))(.*)", line)
    if not m:
        if re.search(r"HOSTMANIFEST|HOSTCOLD|STEPRC|LAUNCH|HH_VER|HH_NEWFILE|HH_FS|resolve", line): other.append(line.rstrip())
        continue
    arm, rep, w, rest = m.groups()
    kv = dict(re.findall(r"(\w+)=(\S+)", rest))
    if "ms" in kv:
        if kv.get("rc", "0") != "0" or kv["ms"] == "-1": bad[(w, arm)] += 1; continue
        rows[(w, arm)].append(int(kv["ms"]))
    else:
        other.append(f"{arm} r{rep} {w} {rest.strip()}")
def q(v):
    v = sorted(v); n = len(v)
    s = f"n={n} med={st.median(v)/1000:.2f}s min={v[0]/1000:.2f} max={v[-1]/1000:.2f}"
    if n >= 8:
        qs = st.quantiles(v, n=4); s += f" IQR={qs[0]/1000:.2f}-{qs[2]/1000:.2f}"
    return s
ws = sorted({w for w, _ in rows} | {w for w, _ in bad})
for w in ws:
    cells = []
    for arm in ("share", "tmpfs", "native"):
        v = rows.get((w, arm)); b = bad.get((w, arm), 0)
        cells.append(f"{arm}: {q(v) if v else '-'}{' FAILED='+str(b) if b else ''}")
    med = {a: st.median(rows[(w, a)]) for a in ("share", "tmpfs", "native") if rows.get((w, a))}
    ratio = ""
    if "share" in med and "tmpfs" in med and med["tmpfs"] > 0: ratio += f" share/tmpfs={med['share']/med['tmpfs']:.1f}x"
    if "share" in med and "native" in med and med["native"] > 0: ratio += f" share/native={med['share']/med['native']:.1f}x"
    print(f"{w:24} | " + " | ".join(cells) + ratio)
if "-v" in sys.argv:
    print("\n".join(other))
