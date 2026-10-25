#!/usr/bin/env bash
# rr-emudhra S2 — the odin legs on #718's CI-accepted head, run ON odin from a
# `git archive <head>` export at ~/fleet/emudhra-s2/tree-<short>:
#   ssh odin-dev bash ~/fleet/emudhra-s2/odin-s2-legs.sh <head>
# Writes only under ~/fleet/emudhra-s2/. Takes odin's fleet-lock for the whole run
# (it re-execs itself under the lock with S2_LOCKED=1).
#   1. FC guest built from the tree (its build runs assets/guest-trust-check.sh)
#   2. the sandbox crate's Firecracker live tier on that guest (CI's own filter)
#   3. -p proxenos-sandbox -p proxenos-daemon with CI linux's env: the guest embedded,
#      the base image built from the tree, every REQUIRE switch (container + FC tiers)
#   4. in-guest: a scratch proxd from step 3's build; `recipe launch --exec` runs
#      `node --version` and assets/guest-trust-check.sh in a Firecracker guest and a
#      container
set -eu
head="${1:?usage: odin-s2-legs.sh <head sha>}"
short="${head:0:8}"
S="$HOME/fleet/emudhra-s2"
tree="$S/tree-$short"
out="$S/out-$short"
here="$S"
if [ -z "${S2_LOCKED:-}" ]; then
  [ -f "$HOME/.fleet-toolchain-env" ] && . "$HOME/.fleet-toolchain-env"
  mkdir -p "$out"
  cd "$tree"
  S2_LOCKED=1 exec tools/fleet/fleet-lock.sh --wait 7200 --eta 90 --name "emudhra-s2 legs $short" \
    -- bash "$here/odin-s2-legs.sh" "$head"
fi
unset PROXENOS_PREBUILT_BASE_IMAGE
cd "$tree"
rc_all=0
step() { echo; echo ">> $(date -u +%FT%TZ) $*"; }

step "FC guest image from the tree"
mkdir -p "$out/fc"
t0=$SECONDS
OUT_DIR="$out/fc" WORKSPACE_DIR="$PWD" SOURCE_DATE_EPOCH=1 assets/firecracker-guest/build.sh > "$out/fc-build.log" 2>&1
echo "fc build $((SECONDS - t0))s"
grep -n "guest-trust-check" "$out/fc-build.log" || { echo "NO guest-trust-check line in fc-build.log"; exit 1; }
archive="$out/fc/proxenos-firecracker-guest.tar.zst"
mkdir -p "$out/fc/unpacked"
zstd -dc "$archive" | tar -C "$out/fc/unpacked" -xf - vmlinux rootdisk.ext4
FCBIN="$HOME/fc-spike/bin/firecracker"
"$FCBIN" --version | head -1
sha256sum "$FCBIN" "$archive" "$out/fc/unpacked/vmlinux" "$out/fc/unpacked/rootdisk.ext4"

export PROXENOS_REQUIRE_LANDLOCK=1 PROXENOS_REQUIRE_SECCOMP_PROBE=1 PROXENOS_REQUIRE_LIVE_SANDBOX=1
export PROXENOS_FIRECRACKER_BINARY="$FCBIN"

step "sandbox crate: Firecracker live tier (CI filter)"
set +e
PROXENOS_LIVE_FIRECRACKER_TESTS=1 \
PROXENOS_FIRECRACKER_GUEST_KERNEL="$out/fc/unpacked/vmlinux" \
PROXENOS_FIRECRACKER_GUEST_ROOTDISK="$out/fc/unpacked/rootdisk.ext4" \
  cargo nextest run -p proxenos-sandbox --success-output immediate --no-fail-fast \
    -E 'test(/^firecracker::live_/)' > "$out/fc-live-sandbox.log" 2>&1
rc=$?; set -e
grep -E '^ +(PASS|FAIL|SKIP)|Summary|skipping |DEFERRED' "$out/fc-live-sandbox.log" | tail -30
echo "fc-live-sandbox exit=$rc"; [ "$rc" -eq 0 ] || rc_all=1

step "sandbox + daemon suites, CI linux env (FC embedded, base image from the tree)"
export PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE="$archive"
export PROXENOS_REQUIRE_FIRECRACKER_TIER=1
export PROXENOS_TEST_FC_GUEST_DIR="$S/fc-guest-shared"
mkdir -p "$PROXENOS_TEST_FC_GUEST_DIR"
cargo build -p proxenos-test-client -p proxenos-daemon > "$out/build.log" 2>&1
set +e
cargo nextest run -p proxenos-sandbox -p proxenos-daemon --success-output immediate --no-fail-fast \
  > "$out/suites.log" 2>&1
rc=$?; set -e
grep -E 'Summary|^ +FAIL' "$out/suites.log" | tail -30
echo "skipping/DEFERRED lines: $(grep -c -E 'DEFERRED|skipping ' "$out/suites.log" || true)"
grep -o -E '[a-z_:]+: in-guest (node|bun) [^ ]+' "$out/suites.log" | sort | uniq -c | head -30
echo "suites exit=$rc"; [ "$rc" -eq 0 ] || rc_all=1
find target -path '*/build/proxenos-sandbox-*/out/proxenos-base-image.tar.zst' -size +1k \
  -exec ls -l --time-style=+%FT%T {} + -exec sha256sum {} + 2>/dev/null || true

step "in-guest checks: scratch proxd (step 3 build), recipe launch --exec"
st="$S/st-$(date +%s)"; home="$st.home"
mkdir -p "$st" "$home" "$st.ws" "$st.harness"
printf '\n[sandbox]\nallow_container = true\n' > "$st/config.toml"
PROXENOS_SKIP_BACKEND_DOCTOR=1 PROXENOS_POOL_PROBE_INTERVAL=86400 \
TMPDIR="$st" XDG_RUNTIME_DIR="$st" HOME="$home" \
DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=/run/user/$(id -u)/bus}" \
  target/debug/proxd --state-dir "$st" --log-level info --backend memory > "$out/proxd.log" 2>&1 &
dpid=$!
for _ in $(seq 1 120); do [ -s "$st/socket-path" ] && break; sleep 1; done
[ -s "$st/socket-path" ] || { echo "proxd never wrote socket-path"; tail -20 "$out/proxd.log"; kill "$dpid"; exit 1; }
tc() { HOME="$home" target/debug/proxenos-test-client --state-dir "$st" "$@"; }
tc recipe list > "$out/recipes.json"
vm_id=$(python3 "$here/s2json.py" id-by-name "$out/recipes.json" claude-code)
tc recipe register --name s2-claude-code-container --tier container > "$out/register-ct.json"
ct_id=$(python3 "$here/s2json.py" any-id "$out/register-ct.json")
echo "recipes: vm(seeded claude-code)=$vm_id container=$ct_id"
pre='PATH=/usr/local/bin:$PATH; export PATH; '
check="$pre$(cat assets/guest-trust-check.sh)"
vers="${pre}node --version; bun --version"
set +e
tc recipe launch "$vm_id" --exec "$vers" --exec "$check" > "$out/ingest-fc.json" 2> "$out/ingest-fc.stderr"
rc_fc=$?
tc recipe launch "$ct_id" --workspace "$st.ws" --harness "$st.harness" --exec "$vers" --exec "$check" \
  > "$out/ingest-ct.json" 2> "$out/ingest-ct.stderr"
rc_ct=$?
set -e
kill -TERM "$dpid"; wait "$dpid" || true
echo "launch exits: fc=$rc_fc ct=$rc_ct"
[ "$rc_fc" -eq 0 ] && [ "$rc_ct" -eq 0 ] || { rc_all=1; tail -5 "$out/ingest-fc.stderr" "$out/ingest-ct.stderr"; }
for leg in fc ct; do
  python3 "$here/s2json.py" report "$out/ingest-$leg.json" "$leg" || rc_all=1
done
echo; echo ">> ALL rc=$rc_all"
exit "$rc_all"
