# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Parse one nextest log into one JSONL record (splices_run.sh calls this).
import sys, json, re, subprocess
sid, log, cmd, exitcode, head, out = sys.argv[1:7]
text = open(log, errors="replace").read()
spl = json.loads(subprocess.check_output(["python3", "-I", sys.argv[7], "--dump"]))
m = re.findall(r"Summary \[.*?\]\s+(\d+) tests? run: (\d+) passed", text)
tests_run = int(m[-1][0]) if m else 0
fails = sorted({re.sub(r"\s+", " ", f.strip()) for f in re.findall(r"^\s+(?:FAIL|TIMEOUT|SIGABRT|SIGSEGV) \[[^\]]*\] (?:\(\s*\d+/\d+\)\s*)?(.+)$", text, re.M)})
compile_err = bool(re.search(r"^error(\[E\d+\])?:", text, re.M)) and tests_run == 0
if compile_err:
    status = "instrument_error"
elif sid == "BASE":
    status = "pass" if exitcode == "0" and not fails else "fail"
else:
    status = "killed" if fails else ("survived" if exitcode == "0" else "instrument_error")
rec = {"id": sid}
if sid != "BASE":
    e = spl[sid]
    rec.update({"file": e[0]["file"], "edit_before": e[0]["before"], "edit_after": e[0]["after"], "replacement_count": e[0]["count"]})
rec.update({"command": cmd, "tests_run": tests_run, "status": status, "failing_tests": fails, "head": head})
with open(out, "a") as f:
    f.write(json.dumps(rec) + "\n")
print(sid, status, tests_run, len(fails))
for x in fails: print("   ", x)
