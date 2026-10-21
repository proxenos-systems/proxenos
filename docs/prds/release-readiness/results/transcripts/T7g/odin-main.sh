#!/usr/bin/env bash
# t7/05 on odin: build the FC + Windows guest images from ~/fleet/t7-05 (this
# branch's entrypoint) and run the Firecracker live arm. Run by the operator:
#   ssh odin-dev 'bash -s -- <HEAD>' < .claude/odin-t7-05.sh
# Writes only under ~/.cache/proxenos-t7-05-<HEAD>/ and ~/fleet/t7-05-<HEAD>/.
set -eu
head="${1:?usage: bash -s -- <head sha>}"
[ -f "$HOME/.fleet-toolchain-env" ] && . "$HOME/.fleet-toolchain-env"
cd "$HOME/fleet/t7-05-$head"
out="$HOME/.cache/proxenos-t7-05-$head"
mkdir -p "$out/fc" "$out/win"
exec tools/fleet/fleet-lock.sh --wait 7200 --eta 90 --name t7-05 -- bash -c '
set -eu
out="$1"
echo ">> FC guest image"
OUT_DIR="$out/fc" WORKSPACE_DIR="$PWD" assets/firecracker-guest/build.sh
mkdir -p "$out/fc/unpacked"
tar --zstd -xf "$out/fc/proxenos-firecracker-guest.tar.zst" -C "$out/fc/unpacked"
echo ">> Windows guest image"
OUT_DIR="$out/win" WORKSPACE_DIR="$PWD" assets/windows-guest/build.sh
sha256sum "$out/win/proxenos-windows-guest.tar.zst"
mkdir -p "$out/win/unpacked"
tar --zstd -xf "$out/win/proxenos-windows-guest.tar.zst" -C "$out/win/unpacked"
sha256sum "$out/win/unpacked/"*
echo ">> FC live arm"
set +e
PROXENOS_LIVE_FIRECRACKER_TESTS=1 \
PROXENOS_FIRECRACKER_BINARY="$HOME/fc-spike/bin/firecracker" \
PROXENOS_FIRECRACKER_GUEST_KERNEL="$out/fc/unpacked/vmlinux" \
PROXENOS_FIRECRACKER_GUEST_ROOTDISK="$out/fc/unpacked/rootdisk.ext4" \
  cargo nextest run -p proxenos-sandbox --test integration --no-capture \
    -E "test(=firecracker::live_fc_per_exec_wall_clock)" > "$out/fc-live.log" 2>&1
rc=$?
grep -E "EXEC-WALL|PASS|FAIL|panicked|skipping" "$out/fc-live.log" | tail -20
echo "fc-live exit=$rc"
echo ">> container live arm (base image built by build.rs from this tree)"
cargo nextest run -p proxenos-sandbox --test integration --no-capture --success-output immediate \
    -E "test(=native_linux::exec_per_exec_wall_clock)" > "$out/container-live.log" 2>&1
rc2=$?
grep -E "EXEC-WALL|PASS|FAIL|panicked|skipping" "$out/container-live.log" | tail -20
echo "container-live exit=$rc2"
[ "$rc" -eq 0 ] && [ "$rc2" -eq 0 ]
' t7-05 "$out"
