#!/usr/bin/env bash
# rr-bun-bump — odin batch, step 2 of 2: the legs. Runs ON odin from a `git archive` export at
# ~/fleet/proxenos-bun-bump/tree-<short>:
#   ssh odin-dev bash ~/fleet/proxenos-bun-bump/odin-bunbump-legs.sh <head sha>
# Modelled on EmudhraGuest/odin/method/odin-s2-legs.sh (same legs, same filters), with the
# rr-bun-bump-c4-2 guards:
#   G1  PROXENOS_CI_APP_CONTAINER is set to 0 EXPLICITLY after the toolchain env is sourced (the
#       toolchain env exports 1), and again as `env PROXENOS_CI_APP_CONTAINER=0` on every command
#       below. No command here is scripts/gate.sh, remote-gate full, or scripts/ci-app-exec.sh;
#       the app tier (the only caller of ci-app-exec.sh) is never reached.
#       Tripwire: the ci-app image id and hash label are read before and after and must be equal.
#   G2  The base image is the session's own: built from the tree by build.rs into the tree's target/,
#       then copied to $HOME/.cache/proxenos-base-image-bun-bump.tar.zst. PROXENOS_PREBUILT_BASE_IMAGE
#       is UNSET, so odin's shared ~/.cache/proxenos-base-image-real.tar.zst is never read or written;
#       its sha256 and mtime are recorded before and after (read-only) and must be equal.
# Writes only under ~/fleet/proxenos-bun-bump/ and the one cache file above. Takes odin's fleet-lock
# for the whole run (re-execs itself under the lock with BB_LOCKED=1).
# v2 (rr-odin-fc-vmm-2): the sanity re-run after odin's VMM update. It differs from v1 (a3d8f81c) in
# the out dir (out-<short>-2; v1's is kept), this file's own name in the re-exec, and a guard that
# refuses unless FCBIN's --version equals the tree's pinned FC_VERSION.
set -eu
head="${1:?usage: odin-bunbump-legs.sh <head sha>}"
short="${head:0:8}"
S="$HOME/fleet/proxenos-bun-bump"
tree="$S/tree-$short"
out="$S/out-$short-2"
OWN_BASE="$HOME/.cache/proxenos-base-image-bun-bump.tar.zst"
SHARED_BASE="$HOME/.cache/proxenos-base-image-real.tar.zst"
if [ -z "${BB_LOCKED:-}" ]; then
  [ -f "$HOME/.fleet-toolchain-env" ] && . "$HOME/.fleet-toolchain-env"
  export PROXENOS_CI_APP_CONTAINER=0        # G1: the toolchain env just exported 1
  [ ! -e "$out" ] || { echo "out dir $out already exists; refusing"; exit 1; }
  mkdir -p "$out"
  cd "$tree"
  BB_LOCKED=1 exec tools/fleet/fleet-lock.sh --wait 7200 --eta 120 --name "rr-bun-bump legs $short" \
    -- bash "$S/odin-bunbump-legs-v2.sh" "$head"
fi
export PROXENOS_CI_APP_CONTAINER=0          # G1 again inside the lock
unset RUNNER_ENVIRONMENT PROXENOS_PREBUILT_BASE_IMAGE FLEET_BASE_IMAGE   # G2
nr() { env PROXENOS_CI_APP_CONTAINER=0 "$@"; }
cd "$tree"
step() { echo; echo ">> $(date -u +%FT%TZ) $*"; }
rc_all=0
[ "$OWN_BASE" != "$SHARED_BASE" ] || { echo "own base path equals the shared one"; exit 1; }
[ "$(cat .bun-version)" = "1.4.4" ] || { echo ".bun-version is not 1.4.4"; exit 1; }
git_head_note="tree from git archive $head"; echo "$git_head_note"
pinned_fc="$(sed -n 's/^FC_VERSION="\(.*\)"$/\1/p' assets/firecracker-vmm/fetch.sh)"
[ -n "$pinned_fc" ] || { echo "no FC_VERSION in assets/firecracker-vmm/fetch.sh"; exit 1; }
fc_got="$("$HOME/fc-spike/bin/firecracker" --version | head -1)"
[ "$fc_got" = "Firecracker $pinned_fc" ] || { echo "VMM guard: $fc_got is not Firecracker $pinned_fc; refusing"; exit 1; }
echo "VMM guard OK: $fc_got (pinned $pinned_fc)"

step "guards: before"
appimg() { podman image inspect localhost/proxenos-ci-app:current --format '{{.Id}} {{index .Config.Labels "systems.proxenos.ci-app-hash"}}' 2>/dev/null || echo "no-image"; }
sharedsum() { if [ -f "$SHARED_BASE" ]; then sha256sum "$SHARED_BASE"; stat -c '%y %s' "$SHARED_BASE"; else echo "shared base image absent"; fi; }
appimg > "$out/ci-app-image.before"; sharedsum > "$out/shared-base.before"
echo "PROXENOS_CI_APP_CONTAINER=$PROXENOS_CI_APP_CONTAINER"; cat "$out/ci-app-image.before" "$out/shared-base.before"

step "FC guest image from the tree"
mkdir -p "$out/fc"; t0=$SECONDS
nr env OUT_DIR="$out/fc" WORKSPACE_DIR="$PWD" SOURCE_DATE_EPOCH=1 assets/firecracker-guest/build.sh > "$out/fc-build.log" 2>&1
echo "fc build $((SECONDS - t0))s"
grep -n "guest-trust-check" "$out/fc-build.log" || { echo "NO guest-trust-check line in fc-build.log"; exit 1; }
fc_archive="$out/fc/proxenos-firecracker-guest.tar.zst"
mkdir -p "$out/fc/unpacked"; zstd -dc "$fc_archive" | tar -C "$out/fc/unpacked" -xf - vmlinux rootdisk.ext4
FCBIN="$HOME/fc-spike/bin/firecracker"; "$FCBIN" --version | head -1
sha256sum "$FCBIN" "$fc_archive" "$out/fc/unpacked/vmlinux" "$out/fc/unpacked/rootdisk.ext4"

step "Windows HCS guest image from the tree (for the mjolnir batch)"
mkdir -p "$out/win"; t0=$SECONDS
nr env OUT_DIR="$out/win" WORKSPACE_DIR="$PWD" SOURCE_DATE_EPOCH=1 assets/windows-guest/build.sh > "$out/win-build.log" 2>&1
echo "win build $((SECONDS - t0))s"
grep -n "guest-trust-check" "$out/win-build.log" || { echo "NO guest-trust-check line in win-build.log"; exit 1; }
win_archive="$out/win/proxenos-windows-guest.tar.zst"
mkdir -p "$out/win/unpacked"; zstd -dc "$win_archive" | tar -C "$out/win/unpacked" -xf - bzImage rootdisk.vhdx
sha256sum "$win_archive" "$out/win/unpacked/bzImage" "$out/win/unpacked/rootdisk.vhdx"

export PROXENOS_REQUIRE_LANDLOCK=1 PROXENOS_REQUIRE_SECCOMP_PROBE=1 PROXENOS_REQUIRE_LIVE_SANDBOX=1
export PROXENOS_FIRECRACKER_BINARY="$FCBIN"

step "sandbox crate: Firecracker live tier (CI filter) on the odin-built guest"
set +e
nr env PROXENOS_LIVE_FIRECRACKER_TESTS=1 \
  PROXENOS_FIRECRACKER_GUEST_KERNEL="$out/fc/unpacked/vmlinux" \
  PROXENOS_FIRECRACKER_GUEST_ROOTDISK="$out/fc/unpacked/rootdisk.ext4" \
  cargo nextest run -p proxenos-sandbox --success-output immediate --no-fail-fast \
    -E 'test(/^firecracker::live_/)' > "$out/fc-live-sandbox.log" 2>&1
rc=$?; set -e
grep -E '^ +(PASS|FAIL|SKIP)|Summary|skipping |DEFERRED' "$out/fc-live-sandbox.log" | tail -30
echo "fc-live-sandbox exit=$rc"; [ "$rc" -eq 0 ] || rc_all=1

step "sandbox + daemon suites, CI linux env (FC embedded; base image built from the tree by build.rs)"
export PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE="$fc_archive"
export PROXENOS_REQUIRE_FIRECRACKER_TIER=1
export PROXENOS_TEST_FC_GUEST_DIR="$S/fc-guest-shared"
mkdir -p "$PROXENOS_TEST_FC_GUEST_DIR"
nr cargo build -p proxenos-test-client -p proxenos-daemon > "$out/build.log" 2>&1
set +e
nr cargo nextest run -p proxenos-sandbox -p proxenos-daemon --success-output immediate --no-fail-fast \
  > "$out/suites.log" 2>&1
rc=$?; set -e
grep -E 'Summary|^ +FAIL' "$out/suites.log" | tail -30
echo "skipping/DEFERRED lines: $(grep -c -E 'DEFERRED|skipping ' "$out/suites.log" || true)"
grep -o -E '[a-z_:]+: in-guest (node|bun) [^ ]+' "$out/suites.log" | sort | uniq -c | head -30
echo "suites exit=$rc"; [ "$rc" -eq 0 ] || rc_all=1
built_base="$(find target -path '*/build/proxenos-sandbox-*/out/proxenos-base-image.tar.zst' -size +1k -print 2>/dev/null | head -1)"
if [ -n "$built_base" ]; then
  ls -l --time-style=+%FT%T "$built_base"; sha256sum "$built_base"
  cp -- "$built_base" "$OWN_BASE" && sha256sum "$OWN_BASE"      # G2: the session's own cache file
else echo "NO tree-built base image found"; rc_all=1; fi

step "Linux rootfs boot with the in-guest bun printed (--no-capture)"
set +e
nr env PROXENOS_PREBUILT_BASE_IMAGE="$OWN_BASE" \
  cargo nextest run -p proxenos-daemon --no-capture --no-fail-fast \
    -E 'test(/live_happy_path_create_exec_destroy/)' > "$out/live-happy-path.log" 2>&1
rc=$?; set -e
grep -E 'live_happy_path: in-guest (node|bun)|PASS|FAIL|Summary' "$out/live-happy-path.log" | tail -12
echo "live-happy-path exit=$rc"; [ "$rc" -eq 0 ] || rc_all=1

step "guards: after"
appimg > "$out/ci-app-image.after"; sharedsum > "$out/shared-base.after"
cmp "$out/ci-app-image.before" "$out/ci-app-image.after" && echo "G1 OK: localhost/proxenos-ci-app:current unchanged" || { echo "G1 VIOLATED"; rc_all=1; }
cmp "$out/shared-base.before" "$out/shared-base.after" && echo "G2 OK: shared base image unchanged" || { echo "G2 VIOLATED"; rc_all=1; }
echo; echo ">> ALL rc=$rc_all"
echo "outputs: $out (win guest for the mjolnir batch: $out/win/unpacked/{bzImage,rootdisk.vhdx})"
exit "$rc_all"
