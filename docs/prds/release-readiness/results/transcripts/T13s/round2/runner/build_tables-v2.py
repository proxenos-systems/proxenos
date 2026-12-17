#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# rr-owed-verify: render the checker's JSON table from the runner's runs-nextest.jsonl and each
# run's raw folder (no row typed by hand). failing = the FAIL lines' names in stderr.log;
# first_issue = the first 'panicked at <file>:<line>' in stderr.log; counts = the verdict's.
# Writes table-nextest.json (every row) and, per splice target, table-<target>.json plus
# predictions-<target>.json (the frozen predictions' rows for that table, byte-equal values), and
# base/<target> (the target at HEAD) for --base-file.
# Usage: python3 -I build_tables-v2.py <batch dir> <runs dir> <tree> <head> <runs jsonl> <package=control label,...>
import json, os, re, subprocess, sys

batch, runs, tree = (os.path.abspath(a) for a in sys.argv[1:4])
HEAD, RUNS_FILE = sys.argv[4], sys.argv[5]
CONTROL = dict(kv.split("=", 1) for kv in sys.argv[6].split(","))
FAIL = re.compile(r"^\s*FAIL \[\s*[\d.]+s\] \(\d+/\d+\) (\S+) (\S+)\s*$")
PANIC = re.compile(r"panicked at ([^\s:]+:\d+):\d+")

recs = [json.loads(l) for l in open(os.path.join(batch, RUNS_FILE))]
preds = json.load(open(os.path.join(batch, "predictions-nextest.json")))["rows"]
rows, targets = [], {}
for r in recs:
    rid = r["run_id"]
    meta = json.load(open(os.path.join(runs, rid, "meta.json")))
    err = open(os.path.join(runs, rid, "stderr.log"), encoding="utf-8").read()
    failing = []
    for line in err.splitlines():
        m = FAIL.match(line)
        if m and f"{m.group(1)} {m.group(2)}" not in failing:
            failing.append(f"{m.group(1)} {m.group(2)}")
    c = meta["verdict"]["counts"]["tests"]
    row = {"label": r["label"], "kind": r["kind"], "run_id": rid, "verdict": meta["verdict"]["kind"],
           "head": HEAD, "test": meta["target"]["argv"][-1],
           "counts": {k: c[k] for k in ("run", "passed", "failed")}, "failing": failing}
    if r["kind"] == "splice":
        p = PANIC.search(err)
        row["first_issue"] = p.group(1) if p else None
        row.update(splice=r["patch"][:-len(".patch")], patch=r["patch"], spliced_sha256=r["spliced_sha256"])
        targets.setdefault(r["target"], []).append(row)
    rows.append(row)

controls = {r["label"]: r for r in rows if r["kind"] == "control"}
def control_for(row):
    pkg = dict(next(x for x in recs if x["label"] == row["label"])["params"])["package"]
    lab = CONTROL[pkg]
    return lab

def write(name, obj):
    with open(os.path.join(batch, name), "w", encoding="utf-8") as f:
        json.dump(obj, f, indent=1, ensure_ascii=False)
        f.write("\n")

write("table-nextest.json", {"suite": "discriminate-package", "polarity": "discriminate", "head": HEAD, "rows": rows})
os.makedirs(os.path.join(batch, "base"), exist_ok=True)
for target, srows in targets.items():
    slug = target.replace("/", "_")
    base = subprocess.run(["git", "-C", tree, "show", f"{HEAD}:{target}"], check=True, capture_output=True).stdout
    open(os.path.join(batch, "base", slug), "wb").write(base)
    import hashlib
    bsha = hashlib.sha256(base).hexdigest()
    ctl_labels = sorted({control_for(r) for r in srows})
    trows = [dict(controls[l], spliced_sha256=bsha) for l in ctl_labels] + srows
    write(f"table-{slug}.json", {"suite": "discriminate-package", "polarity": "discriminate", "head": HEAD, "rows": trows})
    write(f"predictions-{slug}.json", {"rows": {r["label"]: preds[r["label"]] for r in trows}})
    print(slug, [r["label"] for r in trows])
