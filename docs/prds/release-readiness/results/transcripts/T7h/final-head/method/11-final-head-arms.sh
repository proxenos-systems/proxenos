set -u
C=~/rr0278/src/target/debug/proxenos-test-client
S=~/.local/share/proxenos
TPL=~/rr0278/src/assets/apparmor/proxd
restart() { systemctl --user stop proxd-rr0278 2>/dev/null; systemctl --user reset-failed proxd-rr0278 2>/dev/null; systemd-run --user --unit=proxd-rr0278 --setenv=PROXENOS_SKIP_BACKEND_DOCTOR=1 "$S/bin/proxd" >/dev/null; for i in $(seq 1 60); do $C open-session >/dev/null 2>&1 && break; sleep 1; done; P=$(systemctl --user show -p MainPID --value proxd-rr0278); echo "proxd pid=$P label=$(cat /proc/$P/attr/apparmor/current) exe=$(readlink /proc/$P/exe)"; journalctl --user -u proxd-rr0278 --no-pager -o cat --since "-60s" | sed "s/\x1b\[[0-9;]*m//g" | grep -E "host_posture" | tail -1; }
launch() { R=$(TC= $C recipe list | python3 -c "import json,sys; print([r['id'] for r in json.load(sys.stdin) if r['name']=='$1'][0])"); shift; $C recipe launch "$R" "$@" > /tmp/l.json 2>/tmp/l.err; echo "launch-exit=$?"; cat /tmp/l.err | head -3; python3 -c 'import json,base64,sys
try: d=json.load(open("/tmp/l.json"))
except Exception: sys.exit(0)
print("kind", d["launch"]["kind"], "all_steps_ok", d["all_steps_ok"])
[print(base64.b64decode(s["stdout_base64"]).decode().strip()) for s in d["steps"]]'; }
kern() { sudo -n journalctl -k --no-pager -o cat --since "-${1}s" | grep -E 'apparmor="(DENIED|AUDIT)"' | tail -4; echo "(kernel apparmor DENIED/AUDIT lines above, last ${1}s)"; }
echo "## head arms $(date -u +%FT%TZ) sysctl=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns) proxd=$(sha256sum ~/rr0278/src/target/debug/proxd | cut -c1-16)"
sudo -n apparmor_parser -R /etc/apparmor.d/proxd 2>/dev/null; sudo -n rm -f /etc/apparmor.d/proxd
install -m 0755 ~/rr0278/src/target/debug/proxd $S/bin/proxd.tmp && mv $S/bin/proxd.tmp $S/bin/proxd
# The app's fill (systemd.rs apparmor_profile_for): the marker line becomes @{proxd_paths}+="<stable>".
mkdir -p $S/apparmor; sed "s|^# @@PROXENOS_STABLE_PROXD@@\$|@{proxd_paths}+=\"$S/bin/proxd\"|" $TPL > $S/apparmor/proxd; chmod 0644 $S/apparmor/proxd; grep -n "^abi\|proxd_paths" $S/apparmor/proxd
sudo -n apparmor_parser -Q -K -d $S/apparmor/proxd | grep -E "Attachment|Mode"
echo "### F-h: key off, unprofiled"; rm -f $S/config.toml; restart; launch pi --exec-wall-ms 60000 --exec 'uname -r; echo exec-ok'
printf '[sandbox]\nallow_container = true\n' > $S/config.toml
echo "### C1-h: key on, unprofiled (the app's profile file present, not loaded)"; restart; launch c1probe --workspace ~/rr0278/ws --exec 'echo exec-ok'; kern 30
echo "### load with the two lines the hint prints"
sudo -n install -m 0644 $S/apparmor/proxd /etc/apparmor.d/proxd && sudo -n apparmor_parser -r /etc/apparmor.d/proxd && echo loaded
echo "### C2-h: key on, profile loaded"; restart; launch c1probe --workspace ~/rr0278/ws --exec 'cat /proc/self/attr/apparmor/current; echo; readlink /proc/self/ns/user; cat /proc/self/uid_map; grep -cE " tmpfs " /proc/mounts; echo exec-ok'; kern 30
echo "### Q-link: proxd exec'd through a symlinked path, profile loaded (attachment by resolved path)"
ln -sfn $S ~/rr0278/linked-state; systemctl --user stop proxd-rr0278 2>/dev/null; systemctl --user reset-failed proxd-rr0278 2>/dev/null
systemd-run --user --unit=proxd-rr0278 --setenv=PROXENOS_SKIP_BACKEND_DOCTOR=1 ~/rr0278/linked-state/bin/proxd >/dev/null; sleep 4; P=$(systemctl --user show -p MainPID --value proxd-rr0278); echo "via link: exe=$(readlink /proc/$P/exe) label=$(cat /proc/$P/attr/apparmor/current)"
printf 'abi <abi/4.0>,\ninclude <tunables/global>\nprofile proxdlinktest "/home/proxenos/rr0278/linked-state/bin/proxd" flags=(unconfined) {\n  userns,\n}\n' > /tmp/linktest.aa; sudo -n apparmor_parser -R /etc/apparmor.d/proxd; sudo -n apparmor_parser -r /tmp/linktest.aa && echo "loaded a profile naming ONLY the link path"
systemctl --user stop proxd-rr0278; systemctl --user reset-failed proxd-rr0278 2>/dev/null; systemd-run --user --unit=proxd-rr0278 --setenv=PROXENOS_SKIP_BACKEND_DOCTOR=1 ~/rr0278/linked-state/bin/proxd >/dev/null; sleep 4; P=$(systemctl --user show -p MainPID --value proxd-rr0278); echo "link-path profile only: label=$(cat /proc/$P/attr/apparmor/current)"
sudo -n apparmor_parser -R /tmp/linktest.aa; sudo -n apparmor_parser -r /etc/apparmor.d/proxd && echo "shipped profile reloaded"; rm -f ~/rr0278/linked-state
restart
echo "### F-under-profile: the micro-VM tier with proxd profiled"; launch pi --exec-wall-ms 60000 --exec 'echo exec-ok' & sleep 6; for p in $(pgrep -u proxenos firecracker); do echo "firecracker pid=$p label=$(cat /proc/$p/attr/apparmor/current)"; done; wait
echo "### C3: key on, profile loaded, base image gone (a libcontainer failure)"; mv $S/base-image $S/base-image.off; launch c1probe --workspace ~/rr0278/ws --exec 'echo exec-ok'; mv $S/base-image.off $S/base-image
echo "### C3-pair: same failure unprofiled"; sudo -n apparmor_parser -R /etc/apparmor.d/proxd && sudo -n rm /etc/apparmor.d/proxd && echo unloaded; restart; mv $S/base-image $S/base-image.off; launch c1probe --workspace ~/rr0278/ws --exec 'echo exec-ok'; mv $S/base-image.off $S/base-image
echo "## end $(date -u +%FT%TZ) sysctl=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns); /etc/apparmor.d/proxd present? $(ls /etc/apparmor.d/proxd 2>/dev/null || echo no)"
