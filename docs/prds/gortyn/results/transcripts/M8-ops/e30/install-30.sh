#!/bin/bash
# decision 11 signing (epoch 30 / seq 12) — install per runbook §6 (copy beside + mv, no restarts).
#   install-30.sh mac-dev        coordinator-run (local)
#   install-30.sh lines          prints the OPERATOR `!` lines for odin-dev, mjolnir, fsn1
set -euo pipefail
E=~/grant-evidence/8-ops/ceremony; snap=$E/snapshot-30.bin; set_=$E/grant-set-12.bin
[ "$(shasum -a 256 "$snap" | cut -d' ' -f1)" = e4d95834dd48a8b36bb3acceb98fcf4e3041338964bed201a69e6a918019f523 ] || { echo "ABORT snapshot sha"; exit 3; }
[ "$(shasum -a 256 "$set_" | cut -d' ' -f1)" = fe619aabcab258361fdf522a0519482789020cf12e8e3f4feebc17ccf19643a2 ] || { echo "ABORT set sha"; exit 3; }
nowp() { python3 -c 'import datetime;print(datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ"))'; }
case "${1:-}" in
  mac-dev)
    M=~/.proxenos/selfhost/state/mesh
    { echo "# install e30 — mac-dev (compose host) snapshot then set — t_drop $(nowp)"
      cp "$snap" "$M/snapshot.bin.new" && mv -f "$M/snapshot.bin.new" "$M/snapshot.bin"
      cp "$set_" "$M/grant-set.bin.new" && mv -f "$M/grant-set.bin.new" "$M/grant-set.bin"
      echo "dropped; $(nowp)"; shasum -a 256 "$M/snapshot.bin" "$M/grant-set.bin"; } 2>&1 | tee -a "$E/install-30-mac-dev.txt" ;;
  lines)
    cat <<L
! scp -q $snap odin-dev:.proxenos/selfhost/state/mesh/snapshot.bin.new && scp -q $set_ odin-dev:.proxenos/selfhost/state/mesh/grant-set.bin.new && ssh odin-dev 'cd ~/.proxenos/selfhost/state/mesh && mv -f snapshot.bin.new snapshot.bin && mv -f grant-set.bin.new grant-set.bin && sha256sum snapshot.bin grant-set.bin' | tee -a $E/install-30-odin-dev.txt

! scp -q $snap mjolnir:C:/Users/dustin/proxenos-seat/state/mesh/snapshot.bin.new && scp -q $set_ mjolnir:C:/Users/dustin/proxenos-seat/state/mesh/grant-set.bin.new && ssh mjolnir 'powershell -NoProfile -Command "cd C:/Users/dustin/proxenos-seat/state/mesh; Move-Item -Force snapshot.bin.new snapshot.bin; Move-Item -Force grant-set.bin.new grant-set.bin; (Get-FileHash snapshot.bin).Hash.ToLower(); (Get-FileHash grant-set.bin).Hash.ToLower()"' | tee -a $E/install-30-mjolnir.txt

! scp -q $snap root@178.105.149.60:/root/snapshot-30.bin && ssh root@178.105.149.60 "set -e; sha256sum /root/snapshot-30.bin; install -o proxenos -g proxenos -m 0600 /root/snapshot-30.bin /etc/proxenos-agora/snapshot.bin; systemctl reload proxenos-agora; sleep 2; systemctl is-active proxenos-agora; journalctl -u proxenos-agora --since '-15 min' --no-pager | grep -E 'snapshot_installed|SIGHUP|epoch' | tail -6" | tee -a $E/install-30-fsn1.txt
L
    ;;
  *) echo "usage: install-30.sh mac-dev | lines" >&2; exit 2 ;;
esac
