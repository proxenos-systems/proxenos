#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""harness-image hh.log -> per-(metric, arm) distributions vs the comparator, the reference margin, and W6.
usage: analyze.py hh.log TIER(fc|avf|hcs) [first_counted_round=2]
HCS has two comparators: nvm (today's NativeVm tmpfs; the FC margin) and native (today's Native vp9fs
folder; the AVF margin)."""
import re, sys, statistics as st
from collections import defaultdict
log, tier = sys.argv[1], sys.argv[2]
first = int(sys.argv[3]) if len(sys.argv) > 3 else 2
ARMS = {"fc": ["imgu", "imgw", "tmpfs"], "avf": ["img", "vfs"], "hcs": ["img", "nvm", "native"]}[tier]
COMPS = {"fc": ["tmpfs"], "avf": ["vfs"], "hcs": ["nvm", "native"]}[tier]
COMP = COMPS[0]
def margin(comp_arm, comp):  # the design's PROPOSED margin, a reference only
    return max(1.5 * comp, comp + 1000) if comp_arm in ("tmpfs", "nvm") else max(1.1 * comp, comp + 300)
rows = defaultdict(list); bad = defaultdict(int); disk = {}; w6 = defaultdict(dict); notes = []
# A tool whose `--version` printed nothing in a launch ran a torn (emptied) binary there (F1: the destroy lost
# the last writes): its w3 samples in that launch are void as speed numbers, counted as TORN instead.
torn = set()
for line in open(log):
    m = re.match(r"(\S+) HH_VER arm=\S+ (\S+)\s*$", line)
    if m: torn.add((m.group(1), m.group(2)))
lab_re = re.compile(r"^(?P<ph>[ABC])-(?P<arm>[a-z0-9]+)-r?(?P<r>\d+)$")
for line in open(log):
    m = re.match(r"LAUNCH label=(\S+) .*?rc=(-?\d+) host_ms=(\d+) setup_ms=(\S+)", line)
    if m:
        lm = lab_re.match(m.group(1))
        if lm and int(lm["r"]) >= first:
            ph, arm = lm["ph"], lm["arm"]
            if m.group(2) == "0":
                rows[(f"launch{ph}_host", arm)].append(int(m.group(3)))
                if m.group(4).isdigit(): rows[(f"launch{ph}_setup", arm)].append(int(m.group(4)))
            else: bad[(f"launch{ph}_host", arm)] += 1
        continue
    m = re.match(r"(\S+) HH_DISK .*?mode=(\S+).*?fsck_ms=(\d+) mount_ms=(\d+)", line)
    if m and m.group(1) not in disk:
        disk[m.group(1)] = 1
        lm = lab_re.match(m.group(1))
        if lm and int(lm["r"]) >= first:
            rows[(f"disk{lm['ph']}_fsck+mount", lm["arm"])].append(int(m.group(3)) + int(m.group(4)))
        continue
    m = re.match(r"(\S+) HH arm=(\S+) rep=(\S+) w=(\S+)(.*)", line)
    if not m: continue
    label, arm, rep, w, rest = m.groups(); kv = dict(re.findall(r"(\w+)=(\S+)", rest))
    lm = lab_re.match(label)
    if lm and w.startswith("w6_"):  # W6 counts every cycle, the pilot included (labelled by arm+round)
        k = (lm["arm"] if lm["arm"] != "w6sync" else "w6sync-" + arm, lm["r"])
        if w.startswith("w6_man") and not w.endswith("_cred"): w6[k][w] = (kv.get("entries"), kv.get("content"))
        elif w == "w6_marker": w6[k]["marker"] = kv.get("marker")
        elif w == "w6_tail_read": w6[k]["tail"] = kv.get("val")
        continue
    if not lm or int(lm["r"]) < first or lm["arm"] not in ARMS:
        if w.startswith(("x1", "fsckn", "shrink", "lazy", "w7", "w8")): notes.append(line.strip())
        continue
    ph = lm["ph"]; r = lm["r"]
    if "ms" in kv:
        key = f"{w}@{ph}" if w.startswith("w3_") else w
        if w.startswith("w3_") and (label, w.rsplit("_", 1)[1]) in torn: bad[(key + "_TORN", arm)] += 1; continue
        if kv.get("rc", "0") != "0" or kv["ms"] == "-1": bad[(key, arm)] += 1; continue
        if w.startswith("w3sskip") and ph == "C" and arm not in COMPS and kv.get("action") == "install": bad[(key + "_NOSKIP", arm)] += 1
        rows[(key, arm)].append(int(kv["ms"]))
def q(v):
    v = sorted(v); n = len(v)
    s = f"n={n} med={st.median(v)/1000:.2f}s min={v[0]/1000:.2f} max={v[-1]/1000:.2f}"
    if n >= 8: qs = st.quantiles(v, n=4); s += f" IQR={qs[0]/1000:.2f}-{qs[2]/1000:.2f}"
    return s
print(f"# {tier}: rounds >= {first}; comparators = {COMPS}; reference margin: tmpfs/nvm max(1.5x, +1.0 s), vfs/native max(1.1x, +0.3 s)")
for w in sorted({w for w, _ in rows} | {w for w, _ in bad}):
    cells = []; med = {}
    for arm in ARMS:
        v = rows.get((w, arm)); b = bad.get((w, arm), 0)
        cells.append(f"{arm}: {q(v) if v else '-'}{' FAILED=' + str(b) if b else ''}")
        if v: med[arm] = st.median(v)
    ref = ""
    for ca in COMPS:
        if ca not in med: continue
        for arm in ARMS:
            if arm not in COMPS and arm in med:
                c = med[ca]; ratio = med[arm] / c if c else float("inf")
                ref += f" {arm}/{ca}={ratio:.2f}x {'within' if med[arm] <= margin(ca, c) else 'OUTSIDE'}-ref"
    print(f"{w:26} | " + " | ".join(cells) + ref)
print("\n# W6 persistence: entries + content digest (A end vs B start), and the tail marker A wrote last.")
print("# (The metadata digest is not compared: the tail write changes HOME's own mtime after A's manifest.)")
for (arm, r), d in sorted(w6.items()):
    a, b = d.get("w6_manA") or (None, None), d.get("w6_manB") or (None, None)
    ok = a[0] == b[0] and a[1] == b[1] and a[0] is not None
    print(f"{arm} r{r}: entries A={a[0]} B={b[0]} content {'MATCH' if a[1]==b[1] and a[1] else 'DIFF'} tail={'survived' if d.get('tail') and d.get('tail')==d.get('marker') else 'LOST'} => {'PASS' if ok and d.get('tail')==d.get('marker') else 'FAIL'}")
if "-v" in sys.argv: print("\n".join(notes))
