#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# rr-owed-verify batch runner (kept with the batch's records; adapted from rr-relay-inputs'
# run_batch.py). Drives every arm from the FROZEN batch spec, one splice in the tree at a time, in
# a clean detached tree at HEAD. Per splice arm: apply the kept patch, require `git diff --
# <target>` to equal it byte for byte (kept as applied/<label>.applied.patch), record the spliced
# file's sha256, run the panoptest suite, reverse the patch, and require the target back at
# HEAD's bytes and a clean tree. A control records nothing spliced.
# Writes runs-<which>.jsonl (one line per arm).
# Usage: python3 -I run_batch.py <clean tree> <batch dir> <nextest|generic> [label ...]
import hashlib, json, os, subprocess, sys

HEAD = "024850cbf1668655c44e17f4d3e847180e78a39b"
root, batch, which = sys.argv[1], os.path.abspath(sys.argv[2]), sys.argv[3]
only = set(sys.argv[4:])


def git(*a, check=True):
    return subprocess.run(["git", "-C", root, *a], check=check, capture_output=True, text=True)


def sha(path):
    with open(os.path.join(root, path), "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def target_of(patch):
    for line in open(os.path.join(batch, patch), encoding="utf-8"):
        if line.startswith("+++ b/"):
            return line[6:].rstrip("\n")
    sys.exit(f"no target in {patch}")


def panoptest(suite, params):
    argv = ["panoptest", "run", suite, "--root", root, "--json"]
    for k, v in params:
        argv += ["--param", f"{k}={v}"]
    p = subprocess.run(argv, capture_output=True, text=True)
    try:
        verdict = json.loads(p.stdout)
    except json.JSONDecodeError:
        verdict = {"unparsed_stdout": p.stdout[-2000:], "stderr": p.stderr[-2000:]}
    return p.returncode, verdict


assert git("rev-parse", "HEAD").stdout.strip() == HEAD, "wrong head"
assert git("status", "--porcelain").stdout == "", "dirty tree"

if which == "nextest":
    arms = [(a["label"], a["kind"], a["patch"], a["suite"],
             [("package", a["package"]), ("features", a["features"]), ("filter", a["filter"])])
            for a in json.load(open(os.path.join(batch, "batch-nextest.json")))]
else:
    rows = json.load(open(os.path.join(batch, "predictions-generic.json")))["rows"]
    arms = [(label, r["kind"], r.get("patch"), r["suite"], []) for label, r in rows.items()]
if only:
    arms = [a for a in arms if a[0] in only]
    assert {a[0] for a in arms} == only, "unknown label"

os.makedirs(os.path.join(batch, "applied"), exist_ok=True)
out = open(os.path.join(batch, f"runs-{which}.jsonl"), "a", encoding="utf-8")
applied = None
try:
    for label, kind, patch, suite, params in arms:
        rec = {"label": label, "kind": kind, "suite": suite, "params": params}
        if kind == "splice":
            target = target_of(patch)
            base = sha(target)
            git("apply", os.path.join(batch, patch))
            applied = patch
            diff = git("diff", "--", target).stdout
            if diff != open(os.path.join(batch, patch), encoding="utf-8").read():
                raise SystemExit(f"{label}: applied diff differs from the kept patch; stop")
            with open(os.path.join(batch, "applied", f"{label}.applied.patch"), "w", encoding="utf-8") as f:
                f.write(diff)
            rec.update(patch=patch, target=target, base_sha256=base, spliced_sha256=sha(target))
            code, verdict = panoptest(suite, params)
            git("apply", "-R", os.path.join(batch, patch))
            applied = None
            if sha(target) != base or git("status", "--porcelain").stdout != "":
                raise SystemExit(f"{label}: tree not back at HEAD after reverse; stop")
        else:
            code, verdict = panoptest(suite, params)
        rec.update(exit=code, run_id=verdict.get("run_id"), verdict=verdict.get("verdict", verdict))
        out.write(json.dumps(rec) + "\n")
        out.flush()
        print(label, code, rec["run_id"], json.dumps(rec["verdict"])[:200], flush=True)
finally:
    if applied:
        git("apply", "-R", os.path.join(batch, applied), check=False)
