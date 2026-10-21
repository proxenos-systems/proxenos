# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# hhj.py: the jq stand-in for the HCS runner (mjolnir has no jq). Run with python -I.
#   hhj.py launch <json>        -> "setup_ms setup_rc"
#   hhj.py hh <label> <json>    -> the HH lines of every step, prefixed, then a STEPRC line
import base64, json, sys
def load(p):
    try:
        with open(p, encoding="utf-8", errors="replace") as f: return json.load(f)
    except Exception: return {}
mode = sys.argv[1]
if mode == "launch":
    j = load(sys.argv[2]); s = (j.get("launch") or {}).get("setup_report") or {}
    print(s.get("wall_time_elapsed_ms", "na"), s.get("exit_code", "na"))
elif mode == "hh":
    label, j = sys.argv[2], load(sys.argv[3])
    for st in j.get("steps") or []:
        out = base64.b64decode(st.get("stdout_base64") or "").decode("utf-8", "replace")
        for line in out.splitlines():
            if line.startswith("HH"): print(f"{label} {line}")
    rcs = ",".join(f"{st.get('exit_code')}/{st.get('termination_reason')}" for st in j.get("steps") or [])
    print(f"STEPRC label={label} {rcs} destroyed={j.get('destroyed')} ok={j.get('all_steps_ok')}")
elif mode == "id":
    j = load(sys.argv[2]); name = sys.argv[3]
    print(next((r["id"] for r in j if r.get("name") == name), ""))
