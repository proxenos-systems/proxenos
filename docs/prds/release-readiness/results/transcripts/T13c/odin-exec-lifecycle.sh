#!/usr/bin/env bash
# owed t13/03 on odin: build the FC guest image from ~/fleet/exec-lifecycle-<HEAD>
# (a `git archive <HEAD>` export), then run the Firecracker caller-stop leg and the
# container leg with the t7/08 early-stop sweep, and the container killed-CLI
# end-to-end. Run by the operator:
#   ssh odin-dev 'bash -s -- <HEAD>' < .claude/worktrees/rr-exec-lifecycle/.claude/odin-exec-lifecycle.sh
# Writes only under ~/.cache/proxenos-exec-lifecycle-<HEAD>/ and ~/fleet/exec-lifecycle-<HEAD>/.
set -eu
head="${1:?usage: bash -s -- <head sha>}"
[ -f "$HOME/.fleet-toolchain-env" ] && . "$HOME/.fleet-toolchain-env"
# The container legs must run THIS tree's entrypoint (owed t7/04: odin's cached
# base image predates #690), so build.rs builds the base image from the tree.
unset PROXENOS_PREBUILT_BASE_IMAGE
cd "$HOME/fleet/exec-lifecycle-$head"
out="$HOME/.cache/proxenos-exec-lifecycle-$head"
mkdir -p "$out/fc"
exec tools/fleet/fleet-lock.sh --wait 7200 --eta 60 --name exec-lifecycle -- bash -c '
set -eu
out="$1"
echo ">> FC guest image"
OUT_DIR="$out/fc" WORKSPACE_DIR="$PWD" assets/firecracker-guest/build.sh
mkdir -p "$out/fc/unpacked"
tar --zstd -xf "$out/fc/proxenos-firecracker-guest.tar.zst" -C "$out/fc/unpacked"
echo ">> FC live leg"
set +e
PROXENOS_LIVE_FIRECRACKER_TESTS=1 \
PROXENOS_FIRECRACKER_BINARY="$HOME/fc-spike/bin/firecracker" \
PROXENOS_FIRECRACKER_GUEST_KERNEL="$out/fc/unpacked/vmlinux" \
PROXENOS_FIRECRACKER_GUEST_ROOTDISK="$out/fc/unpacked/rootdisk.ext4" \
  cargo nextest run -p proxenos-sandbox --test integration --no-capture \
    -E "test(=firecracker::live_fc_exec_caller_stop)" > "$out/fc-live.log" 2>&1
rc=$?
grep -E "EXEC-STOP|PASS|FAIL|panicked|skipping" "$out/fc-live.log" | tail -20
echo "fc-live exit=$rc"
echo ">> container live leg + t7/08 sweep (base image built by build.rs from this tree)"
PROXENOS_T7_08_SWEEP=1 \
  cargo nextest run -p proxenos-sandbox --test integration --no-capture --success-output immediate \
    -E "test(=native_linux::exec_caller_stop)" > "$out/container-live.log" 2>&1
rc2=$?
grep -E "EXEC-STOP|T7-08|PASS|FAIL|panicked|skipping" "$out/container-live.log" | tail -40
echo "container-live exit=$rc2"
echo ">> container end-to-end: the shipped CLI killed against a real proxd"
cargo build -p proxenos-test-client > "$out/e2e-build.log" 2>&1
PROXENOS_REQUIRE_LIVE_SANDBOX=1 \
  cargo nextest run -p proxenos-daemon --test integration --no-capture --success-output immediate \
    -E "test(=sandbox_live_e2e::live_killed_cli_closes_its_session)" > "$out/container-e2e.log" 2>&1
rc3=$?
grep -E "E2E-DEAD-CLI|PASS|FAIL|panicked|skipping|^Error" "$out/container-e2e.log" | tail -20
echo "container-e2e exit=$rc3"
echo ">> image provenance (the evidence cites these hashes)"
echo "PROXENOS_PREBUILT_BASE_IMAGE=${PROXENOS_PREBUILT_BASE_IMAGE:-<unset>}"
find target -path "*/build/proxenos-sandbox-*/out/proxenos-base-image.tar.zst" -size +1k -exec sha256sum {} + || true
sha256sum "$out/fc/proxenos-firecracker-guest.tar.zst" "$out/fc/unpacked/rootdisk.ext4" || true
[ "$rc" -eq 0 ] && [ "$rc2" -eq 0 ] && [ "$rc3" -eq 0 ]
' exec-lifecycle "$out"
