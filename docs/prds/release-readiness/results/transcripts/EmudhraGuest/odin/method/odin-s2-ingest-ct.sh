#!/usr/bin/env bash
# rr-emudhra S2 — re-run of odin-s2-legs.sh's container in-guest step only. The first
# run's state dir (~/fleet/emudhra-s2/st-<epoch>, 43 chars) overran sun_path for the
# per-sandbox control socket (`<state_dir>/sandbox-sockets/…`); this uses
# ~/fleet/emudhra-s2/c. Same binaries (the legs run's target/debug build of the tree).
#   ssh odin-dev bash ~/fleet/emudhra-s2/odin-s2-ingest-ct.sh <head>
set -eu
head="${1:?usage: odin-s2-ingest-ct.sh <head sha>}"
short="${head:0:8}"
S="$HOME/fleet/emudhra-s2"
tree="$S/tree-$short"
out="$S/out-$short"
if [ -z "${S2_LOCKED:-}" ]; then
  [ -f "$HOME/.fleet-toolchain-env" ] && . "$HOME/.fleet-toolchain-env"
  cd "$tree"
  S2_LOCKED=1 exec tools/fleet/fleet-lock.sh --wait 7200 --eta 10 --name "emudhra-s2 ingest-ct $short" \
    -- bash "$S/odin-s2-ingest-ct.sh" "$head"
fi
cd "$tree"
st="$S/c"; home="$S/c.home"
mkdir "$st" "$home" "$st.ws" "$st.harness"
printf '\n[sandbox]\nallow_container = true\n' > "$st/config.toml"
PROXENOS_SKIP_BACKEND_DOCTOR=1 PROXENOS_POOL_PROBE_INTERVAL=86400 \
TMPDIR="$st" XDG_RUNTIME_DIR="$st" HOME="$home" \
DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=/run/user/$(id -u)/bus}" \
  target/debug/proxd --state-dir "$st" --log-level info --backend memory > "$out/proxd-ct.log" 2>&1 &
dpid=$!
for _ in $(seq 1 120); do [ -s "$st/socket-path" ] && break; sleep 1; done
[ -s "$st/socket-path" ] || { echo "proxd never wrote socket-path"; tail -n 20 "$out/proxd-ct.log"; kill "$dpid"; exit 1; }
tc() { HOME="$home" target/debug/proxenos-test-client --state-dir "$st" "$@"; }
tc recipe register --name s2-claude-code-container --tier container > "$out/register-ct2.json"
ct_id=$(python3 "$S/s2json.py" any-id "$out/register-ct2.json")
echo "recipe: container=$ct_id"
pre='PATH=/usr/local/bin:$PATH; export PATH; '
check="$pre$(cat assets/guest-trust-check.sh)"
vers="${pre}node --version; bun --version"
set +e
tc recipe launch "$ct_id" --workspace "$st.ws" --harness "$st.harness" --exec "$vers" --exec "$check" \
  > "$out/ingest-ct2.json" 2> "$out/ingest-ct2.stderr"
rc_ct=$?
set -e
kill -TERM "$dpid"; wait "$dpid" || true
echo "launch exit: ct=$rc_ct"
[ "$rc_ct" -eq 0 ] || { tail -n 5 "$out/ingest-ct2.stderr"; grep -E 'ERROR|internal sandbox error' "$out/proxd-ct.log" | tail -n 5; exit 1; }
python3 "$S/s2json.py" report "$out/ingest-ct2.json" ct
