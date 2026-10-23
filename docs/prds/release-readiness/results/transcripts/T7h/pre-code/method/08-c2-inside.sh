set -u
C=~/rr0278/src/target/debug/proxenos-test-client
R=$(TC= $C recipe list | python3 -c 'import json,sys; print([r["id"] for r in json.load(sys.stdin) if r["name"]=="c1probe"][0])')
$C recipe launch "$R" --workspace ~/rr0278/ws --exec-wall-ms 60000 --exec 'grep -E "^(Cap(Inh|Prm|Eff|Bnd)|NoNewPrivs|Seccomp):" /proc/self/status; echo; grep -E " (tmpfs|proc|mqueue|devpts) " /proc/mounts; readlink /proc/self/ns/user' > /tmp/c2b.json 2>&1; echo "launch-exit=$?"
python3 -c 'import json,base64; d=json.load(open("/tmp/c2b.json")); [print(base64.b64decode(s["stdout_base64"]).decode(), base64.b64decode(s["stderr_base64"]).decode()) for s in d["steps"]]'
echo "host init userns=$(readlink /proc/1/ns/user)"
sudo -n journalctl -k --no-pager -o cat --since "-30s" | grep -iE "apparmor" | tail -5; echo "(end kernel apparmor lines)"
