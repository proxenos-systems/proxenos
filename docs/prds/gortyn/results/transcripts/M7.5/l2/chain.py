# mac-dev's audit chain, read through the local test-client (read-only). `chain.py last` prints the
# chain's last sequence (a binary search over --since with --limit 1); `chain.py <since>` prints every
# grant.* row for the L2 grant (and every ssh-signing denial) after <since>, plus the counted total.
import json, os, subprocess, sys
GRANT = "touch-mac-dev-github-finite-2"
T = [os.path.expanduser("~/.proxenos/selfhost/bin/test-client"), "--state-dir",
     os.path.expanduser("~/.proxenos/selfhost/state"), "query-audit"]
def page(since, limit):
    out = subprocess.run(T + ["--since", str(since), "--limit", str(limit)], capture_output=True, text=True, check=True).stdout
    return json.loads(out[out.index("["):])
if sys.argv[1] == "last":
    lo, hi = 0, 1
    while page(hi, 1): lo, hi = hi, hi * 2
    while hi - lo > 1:
        mid = (lo + hi) // 2
        if page(mid, 1): lo = mid
        else: hi = mid
    print(f"last_sequence={hi}")
    sys.exit()
since = int(sys.argv[1]); rows = []
while True:
    p = page(since, 10000); rows += p
    if len(p) < 10000: break
    since = p[-1]["sequence"]
mine = [r for r in rows if r["event_kind"].startswith("grant.") and (r["payload"] or {}).get("grant_id") == GRANT]
den = [r for r in rows if r["event_kind"] == "grant.denied" and (r["payload"] or {}).get("class") == "ssh-signing"]
print(f"last_sequence={rows[-1]['sequence'] if rows else since} rows_read={len(rows)}")
for r in sorted({r["sequence"]: r for r in mine + den}.values(), key=lambda r: r["sequence"]):
    p = r["payload"]
    keep = {k: p.get(k) for k in ("grant_id", "reason", "counted", "factor_kind", "factor_policy", "factor_failure",
                                   "approval_wait_ms", "human_in_loop", "factor_key_fp") if k in p}
    print(r["sequence"], r["timestamp"], r["event_kind"], json.dumps(keep, sort_keys=True))
print("counted_true_for_grant=", sum(1 for r in mine if (r["payload"] or {}).get("counted") is True))
