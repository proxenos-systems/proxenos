set -u
C=~/rr0278/src/target/debug/proxenos-test-client
S=~/.local/share/proxenos
restart() { systemctl --user stop proxd-rr0278 2>/dev/null; systemctl --user reset-failed proxd-rr0278 2>/dev/null; systemd-run --user --unit=proxd-rr0278 --setenv=PROXENOS_SKIP_BACKEND_DOCTOR=1 "$S/bin/proxd" >/dev/null; for i in $(seq 1 30); do $C open-session >/dev/null 2>&1 && break; sleep 1; done; P=$(systemctl --user show -p MainPID --value proxd-rr0278); echo "proxd pid=$P label=$(cat /proc/$P/attr/apparmor/current)"; }
R=$(TC= $C recipe list | python3 -c 'import json,sys; print([r["id"] for r in json.load(sys.stdin) if r["name"]=="c1probe"][0])')
echo "## control $(date -u +%FT%TZ)"
sudo -n apparmor_parser -R /etc/apparmor.d/proxd && sudo -n mv /etc/apparmor.d/proxd /tmp/proxd.unloaded && echo profile-removed
restart
echo "-- C1 again, sysctl=1, unprofiled"; $C recipe launch "$R" --workspace ~/rr0278/ws --exec 'echo exec-ok' 2>&1 | grep -oE "code=[a-z_]+|all_steps_ok\": [a-z]+"
sudo -n sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
echo "-- sysctl=0, unprofiled"; $C recipe launch "$R" --workspace ~/rr0278/ws --exec 'echo exec-ok' 2>&1 | grep -oE "code=[a-z_]+|all_steps_ok\": [a-z]+"
sudo -n sysctl -w kernel.apparmor_restrict_unprivileged_userns=1
echo "-- sysctl back to $(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns)"
