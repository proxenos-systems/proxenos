#!/bin/bash
# Seq-13 signing — post-install read-back (runbook §6.3/6.4), READ-ONLY: mac-dev + odin-dev audit rows and tag 98,
# mjolnir's file hashes + icacls, fsn1's agora journal.   post-checks-31.sh <tag>
set -uo pipefail
tag="$1"; D=~/grant-evidence/seq13-ops/ceremony; . ~/grant-evidence/5-ops/seat.sh
{
echo "# post-checks $tag $(date -u +%FT%TZ)"
grep -h "^# expect" "$D"/install-31-*.txt 2>/dev/null | sort -u
for s in mac-dev odin-dev; do
  seat "$s"
  echo "## $s fleet status"
  run "$TC --state-dir $SD fleet status" | jq -c '{device_uuid, installed_epoch, members: ((.members // [])|length), not_after: ([.members[]?.not_after]|unique), peers: [.peers[]? | "\(.device_uuid[0:8])=\(.presence)/\(.path_kind)"]}'
  for k in mesh.snapshot_installed grant.set_installed; do
    echo "-- $k (newest two)"
    run "$TC --state-dir $SD query-audit --kind $k --limit 100000" | jq -c '.[-2:][] | {sequence, timestamp, payload: (.payload | del(.authority_key_hex))}' | cut -c1-500
  done
  echo "-- grant.set_rejected (newest; expect none after the install)"; run "$TC --state-dir $SD query-audit --kind grant.set_rejected --limit 100000" | jq -c '.[-2:][]? | {sequence, timestamp, payload}' | cut -c1-300
done
echo "## mjolnir mesh files"
ssh -o BatchMode=yes mjolnir 'powershell -NoProfile -Command "cd C:/Users/dustin/proxenos-seat/state/mesh; (Get-FileHash snapshot.bin).Hash.ToLower(); (Get-FileHash grant-set.bin).Hash.ToLower(); icacls snapshot.bin; icacls grant-set.bin"'
echo "## fsn1 agora"
ssh -o BatchMode=yes root@178.105.149.60 "systemctl is-active proxenos-agora; journalctl -u proxenos-agora --since '-30 min' --no-pager | grep -E 'snapshot_installed|epoch=31' | tail -4"
} 2>&1 | tee -a "$D/post-checks-$tag.txt"
