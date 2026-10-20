#!/usr/bin/env bash
# t7/05 splice S1 ("host deadline out") on odin: the FC + container arms on a
# tree with ControlHost::exec_in's deadline spliced to None. Run by the
# operator AFTER the main run (odin-t7-05.sh) finished — it reuses that run's
# unpacked FC guest image (S1 leaves the entrypoint untouched):
#   ssh odin-dev 'bash -s -- <HEAD>' < .claude/splices/odin-s1.sh
# Writes only under ~/fleet/t7-05-s1-<HEAD>/ (logs + target/); reads the
# main run's ~/.cache/proxenos-t7-05-<HEAD>/fc/unpacked/.
# Exit 0 = RED-as-expected (both arms failed with the expected panic).
set -eu
head="${1:?usage: bash -s -- <head sha>}"
[ -f "$HOME/.fleet-toolchain-env" ] && . "$HOME/.fleet-toolchain-env"
cd "$HOME/fleet/t7-05-s1-$head"
fc="$HOME/.cache/proxenos-t7-05-$head/fc/unpacked"
for f in vmlinux rootdisk.ext4; do
  if [ ! -f "$fc/$f" ]; then
    echo "refusing: $fc/$f is missing — run the main t7-05 script for $head first" >&2
    exit 2
  fi
done
if ! grep -q 'let deadline: Option<tokio::time::Instant> = None;' \
    crates/proxenos-sandbox/src/backend/control_host.rs; then
  echo "refusing: the S1 splice is not applied in $PWD (patch -p1 < s1.patch first)" >&2
  exit 2
fi
log="$PWD"
exec tools/fleet/fleet-lock.sh --wait 7200 --eta 30 --name t7-05-s1 -- bash -c '
set -eu
fc="$1"; log="$2"
echo ">> S1 FC arm"
set +e
PROXENOS_LIVE_FIRECRACKER_TESTS=1 \
PROXENOS_FIRECRACKER_BINARY="$HOME/fc-spike/bin/firecracker" \
PROXENOS_FIRECRACKER_GUEST_KERNEL="$fc/vmlinux" \
PROXENOS_FIRECRACKER_GUEST_ROOTDISK="$fc/rootdisk.ext4" \
  cargo nextest run -p proxenos-sandbox --test integration --no-capture --success-output immediate \
    -E "test(=firecracker::live_fc_per_exec_wall_clock)" > "$log/fc-s1.log" 2>&1
rc=$?
grep -E "EXEC-WALL|PASS|FAIL|panicked|skipping|never returned" "$log/fc-s1.log" | tail -20
echo "fc-s1 exit=$rc"
echo ">> S1 container arm"
cargo nextest run -p proxenos-sandbox --test integration --no-capture --success-output immediate \
    -E "test(=native_linux::exec_per_exec_wall_clock)" > "$log/container-s1.log" 2>&1
rc2=$?
grep -E "EXEC-WALL|PASS|FAIL|panicked|skipping|never returned" "$log/container-s1.log" | tail -20
echo "container-s1 exit=$rc2"
set -e
if grep -q "skipping" "$log/fc-s1.log" "$log/container-s1.log"; then
  echo "S1 verdict: DEFERRED (a skip line)"
  exit 3
fi
if [ "$rc" -eq 0 ] || [ "$rc2" -eq 0 ]; then
  echo "S1 verdict: NOT RED (splice did not discriminate) — fc exit=$rc container exit=$rc2"
  exit 1
fi
if grep -q "never returned" "$log/fc-s1.log" && grep -q "never returned" "$log/container-s1.log"; then
  echo "S1 verdict: RED-as-expected (both arms: exec_in([... \"sleep 30; true\"]) never returned)"
  exit 0
fi
echo "S1 verdict: RED but NOT the expected panic (no \"never returned\" in a failing log — a build or setup failure is not a splice proof; inspect $log/fc-s1.log and $log/container-s1.log)"
exit 1
' t7-05-s1 "$fc" "$log"
