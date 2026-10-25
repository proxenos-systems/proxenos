#!/usr/bin/env bash
# rr-emudhra S2 — build assets/macos-guest/ for linux/arm64 on x86_64 odin under
# qemu-user binfmt, as ci.yml's guest-image-macos and release.yml's guest-image do
# (OUT_DIR, WORKSPACE_DIR, SOURCE_DATE_EPOCH=1, then build.sh). Run ON odin:
#   ssh odin-dev bash ~/fleet/emudhra-s2/odin-s2-arm64.sh <head>
# Writes only under ~/fleet/emudhra-s2/. Under odin's fleet-lock.
set -eu
head="${1:?usage: odin-s2-arm64.sh <head sha>}"
short="${head:0:8}"
S="$HOME/fleet/emudhra-s2"
tree="$S/tree-$short"
out="$S/out-$short/arm64"
if [ -z "${S2_LOCKED:-}" ]; then
  [ -f "$HOME/.fleet-toolchain-env" ] && . "$HOME/.fleet-toolchain-env"
  mkdir -p "$out"
  cd "$tree"
  S2_LOCKED=1 exec tools/fleet/fleet-lock.sh --wait 7200 --eta 60 --name "emudhra-s2 arm64-qemu $short" \
    -- bash "$S/odin-s2-arm64.sh" "$head"
fi
cd "$tree"
echo ">> binfmt"; cat /proc/sys/fs/binfmt_misc/qemu-aarch64
echo ">> host $(uname -m) $(uname -r)"; command -v docker podman || true
rustup show active-toolchain; rustup target list --installed
t0=$(date +%s)
echo ">> start $(date -u +%FT%TZ)"
set +e
OUT_DIR="$out" WORKSPACE_DIR="$PWD" SOURCE_DATE_EPOCH=1 assets/macos-guest/build.sh > "$out/build.log" 2>&1
rc=$?
set -e
t1=$(date +%s)
echo ">> end $(date -u +%FT%TZ) wall=$((t1 - t0))s exit=$rc"
grep -n -E 'guest-trust-check|bun|Bun|1\.4\.2|exception|qemu|Illegal|SIGILL|Segmentation|core dumped' "$out/build.log" | tail -40
ls -l "$out" ; [ "$rc" -eq 0 ] && sha256sum "$out/proxenos-macos-guest.tar.zst"
exit "$rc"
