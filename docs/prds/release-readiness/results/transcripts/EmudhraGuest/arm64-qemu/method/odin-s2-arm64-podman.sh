#!/usr/bin/env bash
# rr-emudhra S2 (podman variant) — build assets/macos-guest/ for linux/arm64 on x86_64
# odin under qemu-user binfmt, with ci.yml's guest-image-macos inputs (OUT_DIR,
# WORKSPACE_DIR, SOURCE_DATE_EPOCH=1, then build.sh). The ONE deviation from CI: the
# engine. odin's docker client cannot reach /var/run/docker.sock (permission denied,
# odin-s2-arm64.sh's run), and build.sh picks docker whenever it is on PATH, so a
# scratch `docker` shim routes the same calls to rootless podman. Run ON odin:
#   ssh odin-dev bash ~/fleet/emudhra-s2/odin-s2-arm64-podman.sh <head>
# Writes only under ~/fleet/emudhra-s2/. Under odin's fleet-lock.
set -eu
head="${1:?usage: odin-s2-arm64-podman.sh <head sha>}"
short="${head:0:8}"
S="$HOME/fleet/emudhra-s2"
tree="$S/tree-$short"
out="$S/out-$short/arm64-podman"
shim="$S/engine-shim"
if [ -z "${S2_LOCKED:-}" ]; then
  [ -f "$HOME/.fleet-toolchain-env" ] && . "$HOME/.fleet-toolchain-env"
  mkdir -p "$out"
  cd "$tree"
  S2_LOCKED=1 exec tools/fleet/fleet-lock.sh --wait 7200 --eta 60 --name "emudhra-s2 arm64-qemu-podman $short" \
    -- bash "$S/odin-s2-arm64-podman.sh" "$head"
fi
cd "$tree"
mkdir -p "$shim"
printf '#!/bin/sh\nexec /usr/bin/podman "$@"\n' > "$shim/docker"
chmod +x "$shim/docker"
export PATH="$shim:$PATH"
echo ">> engine shim: $(command -v docker) -> $(tail -n 1 "$shim/docker")"; docker --version
echo ">> binfmt"; cat /proc/sys/fs/binfmt_misc/qemu-aarch64
echo ">> host $(uname -m) $(uname -r)"
rustup show active-toolchain; rustup target list --installed
t0=$(date +%s)
echo ">> start $(date -u +%FT%TZ)"
set +e
OUT_DIR="$out" WORKSPACE_DIR="$PWD" SOURCE_DATE_EPOCH=1 assets/macos-guest/build.sh > "$out/build.log" 2>&1
rc=$?
set -e
t1=$(date +%s)
echo ">> end $(date -u +%FT%TZ) wall=$((t1 - t0))s exit=$rc"
grep -n -E 'guest-trust-check|qemu|Illegal|SIGILL|Segmentation|core dumped|ERROR|Error' "$out/build.log" | tail -n 40
ls -l "$out"
[ "$rc" -eq 0 ] && sha256sum "$out/proxenos-macos-guest.tar.zst"
exit "$rc"
