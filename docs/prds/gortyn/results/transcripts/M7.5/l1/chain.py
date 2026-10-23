# Reads odin's audit chain over ssh (test-client query-audit, paged) after a bookmark; prints the
# last sequence and every grant.* row for the L1 grant, plus the finite counted total. Read-only.
import json, subprocess, sys
GRANT = "touch-odin-dev-github-finite-1"
T = "~/.proxenos/selfhost/bin/test-client --state-dir ~/.proxenos/selfhost/state query-audit"
def page(since):
    out = subprocess.run(["ssh", "-o", "BatchMode=yes", "odin-dev", f"{T} --since {since} --limit 10000"],
                         capture_output=True, text=True, check=True).stdout
    return json.loads(out[out.index("["):])
since = int(sys.argv[1]) if len(sys.argv) > 1 else 0
rows = []
while True:
    p = page(since)
    rows += p
    if len(p) < 10000: break
    since = p[-1]["sequence"]
last = rows[-1]["sequence"] if rows else since
mine = [r for r in rows if r["event_kind"].startswith("grant.") and (r["payload"] or {}).get("grant_id") == GRANT]
den = [r for r in rows if r["event_kind"] == "grant.denied" and (r["payload"] or {}).get("class") == "ssh-signing"]
print(f"last_sequence={last} rows_read={len(rows)}")
for r in sorted({r["sequence"]: r for r in mine + den}.values(), key=lambda r: r["sequence"]):
    p = r["payload"]
    keep = {k: p.get(k) for k in ("grant_id", "reason", "counted", "factor_kind", "factor_policy", "factor_failure",
                                   "approval_wait_ms", "human_in_loop", "factor_key_fp") if k in p}
    print(r["sequence"], r["timestamp"], r["event_kind"], json.dumps(keep, sort_keys=True))
print("counted_true_for_grant=", sum(1 for r in mine if (r["payload"] or {}).get("counted") is True))
