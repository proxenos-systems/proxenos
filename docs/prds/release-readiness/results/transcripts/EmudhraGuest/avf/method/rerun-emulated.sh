#!/usr/bin/env bash
# S4 run 2 (ruling rr-emudhra-s4-1 (b)): the AVF leg against S2's odin
# arm64-under-qemu macOS guest, embedded via PROXENOS_PREBUILT_MACOS_GUEST_IMAGE.
# Usage: rerun-emulated.sh <image file> <expected sha256>
# Runs gate.sh avf (it takes the mac-dev lock itself), then the same nextest
# filter with passing output kept, under the lock; then rebuilds proxd +
# test-client with the same image and checks every embedded copy's hash.
set -eu
wt=~/workspace/proxenos/.claude/worktrees/rr-emudhra-s4
img="$1"; want="$2"; out="$wt/.claude/s4/r2"
mkdir "$out"
cd "$wt"
got=$(shasum -a 256 "$img" | awk '{print $1}')
echo "image $img sha256 $got (expected $want)" | tee "$out/image.txt"
[ "$got" = "$want" ] || { echo "sha256 mismatch" >&2; exit 1; }
export PROXENOS_PREBUILT_MACOS_GUEST_IMAGE="$img"

set +e
scripts/gate.sh avf > "$out/gate-avf.log" 2>&1; echo "exit=$?" >> "$out/gate-avf.log"
PROXENOS_LIVE_AVF_TESTS=1 tools/fleet/fleet-lock.sh --lock-dir /tmp/proxenos-macdev.lock.d \
  --name "emudhra-s4 r2 avf nextest ($wt)" --eta 10 -- \
  cargo nextest run --workspace --success-output immediate \
  -E '(package(proxenos-sandbox) & test(native_macos_vm)) | (package(proxenos-daemon) & test(_live_e2e_macos)) | (package(proxenos-daemon) & test(/^ssh_e2e::g1_macos::/))' \
  > "$out/avf-nextest.log" 2>&1; echo "exit=$?" >> "$out/avf-nextest.log"
set -e
cargo build -p proxenos-test-client -p proxenos-daemon --bin proxenos-test-client --bin proxd > "$out/build.log" 2>&1
shasum -a 256 target/debug/build/proxenos-sandbox-*/out/proxenos-macos-guest.tar.zst | tee "$out/embedded-hashes.txt"
grep -E '^(PASS|FAIL|WARN|GATE)|exit=' "$out/gate-avf.log"
grep -E 'in-guest node|Summary|exit=' "$out/avf-nextest.log"
