#!/bin/bash
# gortyn/6.5 ceremony — post-install read-back on the two running seats: epoch 29 / 5 members / seq 11,
# the newest install rows, mesh.peer_removed naming the 3 detached uuids, and mac-dev → odin-dev ssh.   post-checks.sh <tag>
set -uo pipefail
tag="$1"; D=~/grant-evidence/6-ops/ceremony; . ~/grant-evidence/5-ops/seat.sh
{
echo "# post-checks $tag $(date -u +%FT%TZ)"
for s in mac-dev odin-dev; do
  seat "$s"
  echo "## $s fleet status"
  run "$TC --state-dir $SD fleet status" | jq -c '{device_uuid, installed_epoch, members: ((.members // [])|length), not_after: ([.members[]?.not_after]|unique), peers: [.peers[]? | "\(.device_uuid[0:8])=\(.presence)/\(.path_kind)"]}'
  for k in mesh.snapshot_installed grant.set_installed grant.set_aging; do
    echo "-- $k (newest two)"
    run "$TC --state-dir $SD query-audit --kind $k --limit 100000" | jq -c '.[-2:][] | {sequence, timestamp, payload: (.payload | del(.authority_key_hex))}' | cut -c1-400
  done
  echo "-- grant.set_rejected (total; expect 0)"; run "$TC --state-dir $SD query-audit --kind grant.set_rejected --limit 100000" | jq length
  echo "-- mesh.peer_removed (newest 5)"; run "$TC --state-dir $SD query-audit --kind mesh.peer_removed --limit 100000" | jq -c '.[-5:][] | {sequence, timestamp, payload}' | cut -c1-300
done
echo "## mac-dev → odin-dev ssh"; ssh -o BatchMode=yes odin-dev 'hostname; date -u +%FT%TZ'; echo "exit=$?"
} 2>&1 | tee -a "$D/post-checks-$tag.txt"
