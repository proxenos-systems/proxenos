#!/bin/bash
# Seq-13 signing — ingest the phone's two artifacts and verify OFFLINE, before ANY install (runbook §5).
#   verify-31.sh <dir the AirDrop landed in, e.g. ~/Downloads>
# Copies (never moves) snapshot-31.bin + grant-set-13.bin into artifacts/, verifies both against the INSTALLED
# trust anchor, and diffs every verified record against the composed manifest (grants-seq13.json).
set -euo pipefail
E=~/grant-evidence/seq13-ops/ceremony; A=$E/artifacts; M=~/.proxenos/selfhost/state/mesh
X=/Users/dustin/workspace/proxenos/spikes/iroh-mesh/target/debug/examples   # built 2026-10-15 from main b63e7072
SRC=${1:?usage: verify-31.sh <dir holding snapshot-31.bin and grant-set-13.bin>}
test -e "$E/request-31.json" || { echo "ABORT: no request-31.json (compose first)"; exit 2; }
test ! -e "$A" || { echo "ABORT: $A exists"; exit 2; }
mkdir "$A"; cp "$SRC/snapshot-31.bin" "$SRC/grant-set-13.bin" "$A/"
{
echo "# offline verify e31 / seq 13 — BEFORE any install — $(date -u +%FT%TZ)"
shasum -a 256 "$A/snapshot-31.bin" "$A/grant-set-13.bin" "$M/root-pub.sec1" "$X/verify_snapshot" "$X/verify_grant_set"
echo "## verify_snapshot (production, installed trust anchor)"
"$X/verify_snapshot" "$A/snapshot-31.bin" "$M/root-pub.sec1" production > "$E/verify-snapshot-31.json"
jq -c 'del(.admitted)' "$E/verify-snapshot-31.json"
jq -r '.admitted[] | "  \(.device_uuid)  \(.confirmation_words)"' "$E/verify-snapshot-31.json"
jq -e '.verified == true and .epoch == 31 and .member_count == 5' "$E/verify-snapshot-31.json" >/dev/null && echo "snapshot: verified, epoch 31, 5 members"
diff <(jq -r '.admitted[].device_uuid' "$E/verify-snapshot-31.json" | sort) \
     <(printf '%s\n' 23ce9d5d-e370-4b66-94c0-76ee83475710 47a22b92-ecae-4dfc-8e0b-028ea98c47c9 605462cd-ae0f-474f-8e31-a2f4e9b9c8c2 \
                     c41d6486-5f89-4b3e-9e51-357baef8e1da e1f22cd0-d1a9-400d-96c3-15a3c756f2bf) && echo "members: the same 5 uuids"
echo "## verify_grant_set (as mac-dev)"
"$X/verify_grant_set" "$A/grant-set-13.bin" "$M/root-pub.sec1" 47a22b92-ecae-4dfc-8e0b-028ea98c47c9 > "$E/verify-set-13.json"
jq -c 'del(.records)' "$E/verify-set-13.json"
jq -e '.verified == true and .seq == 13 and .record_count == 11 and .dropped_unverifiable == 0 and .scope_device_uuid == null' \
  "$E/verify-set-13.json" >/dev/null && echo "set: verified, seq 13, 11 records, 0 unverifiable, fleet-wide"
W='walk(if type == "array" then sort else . end) | with_entries(select(.key != "use_count" or .value != null))'
diff <(jq -S -c ".records[] | $W" "$E/grants-seq13.json" | sort) <(jq -S -c ".records[] | $W" "$E/verify-set-13.json" | sort) \
  && echo "records: every verified record == the composed manifest (11)"
} 2>&1 | tee "$E/offline-verify-31.txt"
