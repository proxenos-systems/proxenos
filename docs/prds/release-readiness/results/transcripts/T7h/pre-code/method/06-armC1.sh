set -u
C=~/rr0278/src/target/debug/proxenos-test-client
S=~/.local/share/proxenos
echo "## arm C1 $(date -u +%FT%TZ) sysctl=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns)"
printf '[sandbox]\nallow_container = true\n' > $S/config.toml; cat $S/config.toml
systemctl --user restart proxd-rr0278 2>/dev/null || true
systemctl --user stop proxd-rr0278 2>/dev/null; systemctl --user reset-failed proxd-rr0278 2>/dev/null
systemd-run --user --unit=proxd-rr0278 --setenv=PROXENOS_SKIP_BACKEND_DOCTOR=1 "$S/bin/proxd"
for i in $(seq 1 30); do $C open-session >/dev/null 2>&1 && break; sleep 1; done
P=$(systemctl --user show -p MainPID --value proxd-rr0278); echo "proxd pid=$P label=$(cat /proc/$P/attr/apparmor/current) exe=$(readlink /proc/$P/exe)"
journalctl --user -u proxd-rr0278 --no-pager -o cat --since "-40s" | sed "s/\x1b\[[0-9;]*m//g" | grep -E "host_posture|container tier" 
$C recipe list | python3 -c 'import json,sys; [print(r["id"], r["name"], r.get("kind_requested")) for r in json.load(sys.stdin)]' | grep c1probe || $C recipe register --name c1probe --harness pi --tier container | head -5
R=$(TC= $C recipe list | python3 -c 'import json,sys; print([r["id"] for r in json.load(sys.stdin) if r["name"]=="c1probe"][0])')
mkdir -p ~/rr0278/ws
echo "launch c1probe $R (container tier)"
$C recipe launch "$R" --workspace ~/rr0278/ws --exec-wall-ms 60000 --exec 'id; cat /proc/self/uid_map; mkdir -p /tmp/x && mount -t tmpfs none /tmp/x && echo tmpfs-ok; echo exec-ok' 2>&1 | head -60; echo "launch-exit=${PIPESTATUS[0]}"
journalctl --user -u proxd-rr0278 --no-pager -o cat --since "-60s" | sed "s/\x1b\[[0-9;]*m//g" | grep -iE "WARN|ERROR|apparmor|libcontainer" | head -20
sudo -n journalctl -k --no-pager -o cat --since "-90s" | grep -iE "apparmor" | tail -10
