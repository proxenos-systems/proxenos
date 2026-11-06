#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Owed t8/07: prove the seed-archive table lines discriminate.

Run from the repo root on a clean tree at the head under proof, with panoptest
on PATH. Each splice is an exact-text edit written out as a patch
(<out>/splices/<id>.patch), then `git apply`'d, checked as made against
`git diff`, run through the panoptest suite that holds its pin, reversed, and the
file's sha256 re-checked. A splice must read VIOLATED with the named lines
FAILing; one control per suite must read MET. Output: <out>/table-splices.jsonl.

    python3 -I table-splices.py <out dir>
"""
import hashlib
import json
import pathlib
import re
import subprocess
import sys

FUZZ_SH = "scripts/fuzz.sh"
PRODUCER = "scripts/fuzz-seed-archive.py"
TABLE = "fuzz-sh-table"
FILTER = "ci-change-filter-table"

# (id, suite, file, exact text, replacement)
SPLICES = [
    ("t1-mktemp-unchecked", TABLE, FUZZ_SH,
     '  [ -d "$SEED_ARCHIVE_DIR" ] \\\n    || instrument "could not make a temp dir for $zip" "check TMPDIR and its free space"\n', ""),
    ("t2-no-cleanup-trap", TABLE, FUZZ_SH,
     "trap '[ -z \"$SEED_ARCHIVE_DIR\" ] || rm -rf \"$SEED_ARCHIVE_DIR\"' EXIT\n", ""),
    ("t3-archive-not-counted", TABLE, FUZZ_SH, "    n=$((n + harvested))\n", ""),
    ("t4-replay-skips-the-archive", TABLE, FUZZ_SH,
     '    corpora=("$dir" "$SEED_ARCHIVE_DIR")\n', ""),
    ("t5-explore-skips-the-archive", TABLE, FUZZ_SH,
     '  [ -z "$SEED_ARCHIVE_DIR" ] || corpora=("$FUZZ_DIR/corpus/$target" "$SEED_ARCHIVE_DIR")\n', ""),
    ("t6-corrupt-archive-not-refused", TABLE, FUZZ_SH,
     '    || instrument "could not extract $zip" "restore it (git checkout -- $zip); python3 on PATH"\n', "    || true\n"),
    ("t7-empty-archive-not-refused", TABLE, FUZZ_SH,
     '    [ "$harvested" -gt 0 ] || instrument "empty seed archive for $target" "rebuild it (scripts/fuzz-seed-archive.py) or restore it"\n', ""),
    ("t8-producer-opens-before-refusing", TABLE, PRODUCER,
     "    if not entries:\n", '    zipfile.ZipFile(output, "w").close()\n    if not entries:\n'),
    ("t9-producer-deflates", TABLE, PRODUCER,
     "            info.create_system = 3\n", "            info.create_system = 3\n            info.compress_type = zipfile.ZIP_DEFLATED\n"),
    ("t10-producer-keeps-named-seeds", TABLE, PRODUCER,
     "if data not in seeds]", "if data is not None]"),
    ("t11-producer-real-timestamp", TABLE, PRODUCER,
     "date_time=(1980, 1, 1, 0, 0, 0)", "date_time=(2020, 1, 1, 0, 0, 0)"),
    ("t12-filter-misses-the-producer", FILTER, ".github/workflows/ci.yml",
     "scripts/fuzz-sh-table.sh scripts/fuzz-seed-archive.py scripts/ci-change-filter.sh", "scripts/fuzz-sh-table.sh scripts/ci-change-filter.sh"),
]


def sh(*args, check=True):
    return subprocess.run(args, check=check, capture_output=True, text=True).stdout


def sha(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def panoptest(root, suite):
    out = subprocess.run(["panoptest", "run", suite, "--root", root],
                         capture_output=True, text=True).stdout
    run = re.search(r"^run (\S+)", out, re.M).group(1)
    verdict = re.search(r"^suite [^:]+: ([A-Za-z_]+)", out, re.M).group(1)
    log = pathlib.Path(root, ".panoptest/runs", run, "stdout.log").read_text(errors="replace")
    failing = re.findall(r"^FAIL(?: \([^\n]*?\))?\s+(\S+)\s*$", log, re.M)
    # A filter-table line is `FAIL  <name>` too; a `row` failure prints its reason first.
    return run, verdict, failing, sum(1 for l in log.splitlines() if l.startswith(("PASS", "FAIL")))


def main():
    out = pathlib.Path(sys.argv[1])
    (out / "splices").mkdir(parents=True, exist_ok=True)
    if sh("git", "status", "--porcelain").strip():
        sys.exit("tree not clean")
    root = str(pathlib.Path.cwd())
    head = sh("git", "rev-parse", "--short=8", "HEAD").strip()
    rows = []
    for sid, suite, path, old, new in SPLICES:
        p = pathlib.Path(path)
        before = sha(path)
        s = p.read_text()
        if s.count(old) != 1:
            sys.exit(f"{sid}: anchor count {s.count(old)}")
        p.write_text(s.replace(old, new))
        patch = out / "splices" / f"{sid}.patch"
        patch.write_text(sh("git", "diff", "--", path))
        sh("git", "apply", "-R", str(patch))
        if sha(path) != before:
            sys.exit(f"{sid}: restore mismatch while making the patch")
        sh("git", "apply", str(patch))
        try:
            if sh("git", "diff", "--", path) != patch.read_text():
                sys.exit(f"{sid}: did not land as made")
            run, verdict, failing, lines = panoptest(root, suite)
        finally:
            sh("git", "apply", "-R", str(patch))
        if sha(path) != before:
            sys.exit(f"{sid}: restore mismatch after the run")
        rows.append({"id": sid, "patch": f"splices/{sid}.patch",
                     "patch_sha256_16": sha(patch)[:16], "file": path, "head": head,
                     "suite": suite, "run_id": run, "verdict": verdict,
                     "lines": lines, "failing": failing})
        print(f"{sid} | {suite} | {run} | {verdict} | {lines} lines | {len(failing)} FAIL: {', '.join(failing)}", flush=True)
    for suite in (TABLE, FILTER):
        run, verdict, failing, lines = panoptest(root, suite)
        rows.append({"id": f"control-{suite}", "patch": None, "patch_sha256_16": None, "file": None,
                     "head": head, "suite": suite, "run_id": run, "verdict": verdict,
                     "lines": lines, "failing": failing})
        print(f"control-{suite} | {run} | {verdict} | {lines} lines | {len(failing)} FAIL", flush=True)
    (out / "table-splices.jsonl").write_text(
        "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))
    if sh("git", "status", "--porcelain", "--", "scripts", ".github").strip():
        sys.exit("tree not clean after the batch")


main()
