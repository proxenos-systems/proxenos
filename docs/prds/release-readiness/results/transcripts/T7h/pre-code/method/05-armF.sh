set -u
C=~/rr0278/src/target/debug/proxenos-test-client
echo "## arm F $(date -u +%FT%TZ) sysctl=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns)"
P=$(systemctl --user show -p MainPID --value proxd-rr0278); echo "proxd pid=$P label=$(cat /proc/$P/attr/apparmor/current) exe=$(readlink /proc/$P/exe)"
$C recipe list | python3 -c 'import json,sys; [print(r["id"], r["name"], r.get("kind_requested")) for r in json.load(sys.stdin)]'
PI=$(TC= $C recipe list | python3 -c 'import json,sys; print([r["id"] for r in json.load(sys.stdin) if r["name"]=="pi"][0])')
echo "launch pi recipe $PI (default tier)"
$C recipe launch "$PI" --exec-wall-ms 60000 --exec 'uname -r; id; cat /proc/1/cgroup | head -2; mount | grep -E " / | /harness " ; echo exec-ok'; echo "launch-exit=$?"
journalctl --user -u proxd-rr0278 --no-pager -o cat --since "-90s" | sed "s/\x1b\[[0-9;]*m//g" | grep -iE "WARN|ERROR|userns|apparmor|firecracker|sandbox" | head -20
echo "--- userns visible during F?"; ls -l /proc/$P/ns/user; for p in $(pgrep -u proxenos firecracker); do echo "fc pid $p ns=$(readlink /proc/$p/ns/user) label=$(cat /proc/$p/attr/apparmor/current)"; done; echo "init ns=$(readlink /proc/self/ns/user)"
