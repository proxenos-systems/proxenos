#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Summarize `network events` JSON for one sandbox: host, decision, count, bytes down.
import json, sys, collections
ev = json.load(open(sys.argv[1])); sb = sys.argv[2] if len(sys.argv) > 2 else None
agg = collections.defaultdict(lambda: [0, 0, set()])
for e in ev:
    if sb and e["sandbox_id"] != sb: continue
    k = (e["destination_host"], e["destination_port"], e["decision"])
    agg[k][0] += 1; agg[k][1] += e.get("bytes_downloaded") or 0
    if e.get("reason"): agg[k][2].add(e["reason"])
for (h, p, d), (n, b, r) in sorted(agg.items()):
    print(f"{d:8} {h}:{p}  n={n}  down={b/1e6:.1f}MB  {','.join(sorted(r))}")
