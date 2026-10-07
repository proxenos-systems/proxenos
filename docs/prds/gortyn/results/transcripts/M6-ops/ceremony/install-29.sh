#!/bin/bash
# gortyn/6.5 ceremony (epoch 29 / seq 11) — install per runbook §6 (copy beside + mv, no restarts). Adapted from 5-ops/install.sh:
# frigg/fulla are off production (no step); the stopped `mac` seat is NOT touched (its dir is RETAINED as-is).
#   install-29.sh <snapshot.bin> <grant-set.bin> <step>      steps: mac-dev | odin-dev | mjolnir | fsn1 (fsn1 = print the operator line)
set -euo pipefail
snap="$1"; set_="$2"; step="$3"
D="$(cd "$(dirname "$0")" && pwd)"; OUT="$D/install-29-$step.txt"
nowp() { python3 -c 'import datetime;print(datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ"))'; }
drop_remote() { # host statedir file-local target-name
  local host="$1" sd="$2" f="$3" name="$4"
  scp -q "$f" "$host:$sd/mesh/$name.new"
  ssh -o BatchMode=yes "$host" "mv -f $sd/mesh/$name.new $sd/mesh/$name && sha256sum $sd/mesh/$name"
}
{
case "$step" in
  mac-dev)
    M=~/.proxenos/selfhost/state/mesh
    echo "# install e29 — mac-dev (compose host) snapshot then set — t_drop $(nowp)"
    cp "$snap" "$M/snapshot.bin.new" && mv -f "$M/snapshot.bin.new" "$M/snapshot.bin"
    cp "$set_" "$M/grant-set.bin.new" && mv -f "$M/grant-set.bin.new" "$M/grant-set.bin"
    echo "dropped; $(nowp)"; shasum -a 256 "$M/snapshot.bin" "$M/grant-set.bin"
    echo "## daemon pid (no restart)"; pgrep -f 'selfhost/bin/current|selfhost/state' | head -3 || true ;;
  odin-dev)
    echo "# install e29 — odin-dev snapshot then set — t_drop $(nowp)"
    drop_remote odin-dev .proxenos/selfhost/state "$snap" snapshot.bin
    drop_remote odin-dev .proxenos/selfhost/state "$set_" grant-set.bin
    echo "dropped; $(nowp)" ;;
  mjolnir)
    echo "# install e29 — mjolnir: files only (no proxd process at 2026-10-06 18:2xZ — checked, not assumed) — $(nowp)"
    ssh -o BatchMode=yes mjolnir 'powershell -NoProfile -Command "Get-Process proxd -ErrorAction SilentlyContinue | Format-Table Id,Path; exit 0"'
    scp -q "$snap" mjolnir:C:/Users/dustin/m74/state/mesh/snapshot.bin
    scp -q "$set_" mjolnir:C:/Users/dustin/m74/state/mesh/grant-set.bin
    ssh -o BatchMode=yes mjolnir 'powershell -NoProfile -Command "(Get-FileHash C:/Users/dustin/m74/state/mesh/snapshot.bin).Hash.ToLower(); (Get-FileHash C:/Users/dustin/m74/state/mesh/grant-set.bin).Hash.ToLower()"'
    echo "done $(nowp)" ;;
  fsn1)
    e=$(basename "$snap")
    echo "# fsn1 (agora) boot-file refresh — snapshot ONLY — OPERATOR-RUN (auto mode denies fsn1 writes):"
    echo "! scp -q $snap root@178.105.149.60:/root/$e && ssh root@178.105.149.60 \"set -e; sha256sum /root/$e; install -o proxenos -g proxenos -m 0600 /root/$e /etc/proxenos-agora/snapshot.bin; ls -l /etc/proxenos-agora/snapshot.bin; systemctl reload proxenos-agora; sleep 2; systemctl is-active proxenos-agora; systemctl show -p NRestarts -p ActiveEnterTimestamp proxenos-agora; journalctl -u proxenos-agora --since '-15 min' --no-pager | grep -E 'snapshot_installed|SIGHUP|epoch|current' | tail -8\"" ;;
  *) echo "unknown step $step" >&2; exit 2 ;;
esac
} 2>&1 | tee -a "$OUT"
