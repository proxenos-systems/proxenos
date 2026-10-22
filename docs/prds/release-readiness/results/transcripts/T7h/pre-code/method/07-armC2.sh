set -u
C=~/rr0278/src/target/debug/proxenos-test-client
S=~/.local/share/proxenos
echo "## arm C2 $(date -u +%FT%TZ) sysctl=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns)"
sudo -n install -m 0644 /tmp/proxd.apparmor /etc/apparmor.d/proxd && sudo -n apparmor_parser -r /etc/apparmor.d/proxd && echo profile-loaded
cat $S/config.toml
restart() { systemctl --user stop proxd-rr0278 2>/dev/null; systemctl --user reset-failed proxd-rr0278 2>/dev/null; systemd-run --user --unit=proxd-rr0278 --setenv=PROXENOS_SKIP_BACKEND_DOCTOR=1 "$S/bin/proxd" >/dev/null; for i in $(seq 1 30); do $C open-session >/dev/null 2>&1 && break; sleep 1; done; P=$(systemctl --user show -p MainPID --value proxd-rr0278); echo "proxd pid=$P label=$(cat /proc/$P/attr/apparmor/current) legacy=$(cat /proc/$P/attr/current) exe=$(readlink /proc/$P/exe)"; }
restart
journalctl --user -u proxd-rr0278 --no-pager -o cat --since "-30s" | sed "s/\x1b\[[0-9;]*m//g" | grep -E "host_posture"
R=$(TC= $C recipe list | python3 -c 'import json,sys; print([r["id"] for r in json.load(sys.stdin) if r["name"]=="c1probe"][0])')
$C recipe launch "$R" --workspace ~/rr0278/ws --exec-wall-ms 60000 --exec 'id; cat /proc/self/uid_map; cat /proc/self/attr/apparmor/current; echo; mkdir -p /tmp/x && mount -t tmpfs none /tmp/x && grep " /tmp/x " /proc/mounts && echo tmpfs-ok; unshare -Ur true && echo nested-userns-ok; echo exec-ok' > /tmp/c2.json 2>&1; echo "launch-exit=$?"
python3 - <<'PY'
import json,base64
d=json.load(open("/tmp/c2.json"))
print("kind", d["launch"]["kind"], "all_steps_ok", d["all_steps_ok"])
for s in d["steps"]:
    print("exit", s["exit_code"], "err", s["error"]); print(base64.b64decode(s["stdout_base64"]).decode()); print("stderr:", base64.b64decode(s["stderr_base64"]).decode())
PY
sudo -n journalctl -k --no-pager -o cat --since "-60s" | grep -iE "apparmor" | tail -8
echo "## Q2 rename attach $(date -u +%FT%TZ)"
cp $S/bin/proxd $S/bin/proxd.tmp && chmod 0755 $S/bin/proxd.tmp && mv $S/bin/proxd.tmp $S/bin/proxd && ls -li $S/bin/proxd
restart
