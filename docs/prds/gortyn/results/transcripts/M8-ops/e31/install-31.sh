#!/bin/bash
# Seq-13 signing — the per-seat install (runbook §6: copy beside + mv inside mesh/, no restarts). Every line is
# OPERATOR-run (`! install-31.sh <seat>`), after checking the artifacts are the verified ones.
#   install-31.sh mac-dev | odin-dev | mjolnir | fsn1
# Windows: scp creates the .new file INSIDE mesh\, so it takes mesh's inherited entries; the move stays in that
# directory (tools/fleet/test-mesh.md: never move a mesh file in from ELSEWHERE). The mjolnir line ends with a
# read-only icacls of the two files.
set -euo pipefail
E=~/grant-evidence/seq13-ops/ceremony; snap=$E/artifacts/snapshot-31.bin; set_=$E/artifacts/grant-set-13.bin
grep -q '^records: every verified record == the composed manifest (11)$' "$E/offline-verify-31.txt" || { echo "ABORT: the offline verify has not passed"; exit 3; }
S1=$(shasum -a 256 "$snap" | cut -d' ' -f1); S2=$(shasum -a 256 "$set_" | cut -d' ' -f1)
grep -q "$S1  $snap" "$E/offline-verify-31.txt" && grep -q "$S2  $set_" "$E/offline-verify-31.txt" || { echo "ABORT: artifacts changed since the verify"; exit 3; }
case "${1:-}" in
  mac-dev)
    M=~/.proxenos/selfhost/state/mesh
    { date -u +%FT%TZ; cp "$snap" "$M/snapshot.bin.new" && mv -f "$M/snapshot.bin.new" "$M/snapshot.bin" \
        && cp "$set_" "$M/grant-set.bin.new" && mv -f "$M/grant-set.bin.new" "$M/grant-set.bin" \
        && shasum -a 256 "$M/snapshot.bin" "$M/grant-set.bin"; } 2>&1 | tee -a "$E/install-31-mac-dev.txt" ;;
  odin-dev)
    { scp -q "$snap" odin-dev:.proxenos/selfhost/state/mesh/snapshot.bin.new && scp -q "$set_" odin-dev:.proxenos/selfhost/state/mesh/grant-set.bin.new \
        && ssh odin-dev 'cd ~/.proxenos/selfhost/state/mesh && mv -f snapshot.bin.new snapshot.bin && mv -f grant-set.bin.new grant-set.bin && date -u +%FT%TZ && sha256sum snapshot.bin grant-set.bin'; } 2>&1 | tee -a "$E/install-31-odin-dev.txt" ;;
  mjolnir)
    { scp -q "$snap" mjolnir:C:/Users/dustin/proxenos-seat/state/mesh/snapshot.bin.new && scp -q "$set_" mjolnir:C:/Users/dustin/proxenos-seat/state/mesh/grant-set.bin.new \
        && ssh mjolnir 'powershell -NoProfile -Command "cd C:/Users/dustin/proxenos-seat/state/mesh; Move-Item -Force snapshot.bin.new snapshot.bin; Move-Item -Force grant-set.bin.new grant-set.bin; (Get-Date).ToUniversalTime().ToString(\"o\"); (Get-FileHash snapshot.bin).Hash.ToLower(); (Get-FileHash grant-set.bin).Hash.ToLower(); icacls snapshot.bin; icacls grant-set.bin"'; } 2>&1 | tee -a "$E/install-31-mjolnir.txt" ;;
  fsn1)
    { scp -q "$snap" root@178.105.149.60:/root/snapshot-31.bin && ssh root@178.105.149.60 "set -e; sha256sum /root/snapshot-31.bin; install -o proxenos -g proxenos -m 0600 /root/snapshot-31.bin /etc/proxenos-agora/snapshot.bin; systemctl reload proxenos-agora; sleep 2; systemctl is-active proxenos-agora; journalctl -u proxenos-agora --since '-15 min' --no-pager | grep -E 'snapshot_installed|SIGHUP|epoch' | tail -6"; } 2>&1 | tee -a "$E/install-31-fsn1.txt" ;;
  *) echo "usage: install-31.sh mac-dev | odin-dev | mjolnir | fsn1" >&2; exit 2 ;;
esac
{ echo "# expect: snapshot $S1"; echo "# expect: set      $S2"; } | tee -a "$E/install-31-expect.txt"
