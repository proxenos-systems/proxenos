#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for where selfhost stages a Linux bundle's Firecracker VMM and
# its YubiKey approval helper, proxenos-factor (gortyn/phase-7, P7-15).
# proxd looks for `firecracker` beside its RESOLVED executable (on Linux
# /proc/self/exe follows every link), and since gortyn/6.1 that is the build's
# own directory: current -> proxd-<stamp> -> builds/<stamp>/proxd. A VMM left in
# bin/ is never found there, the daemon falls back to PATH, and the micro-VM
# tier drops off with no error, so each row resolves the daemon's directory the
# way the kernel does and looks for the VMM beside it. The helper is found the
# same way (decision 3: beside proxd, never PATH): one left elsewhere means a
# seat with an enrolled YubiKey that never asks.
#
# selfhost is SOURCED (it stops before its dispatch when not executed), with
# OS=Linux and fake binaries, so stamp, point_current and prune run for real
# against a scratch SELFHOST_HOME. Registered in panoptest.toml.
# shellcheck disable=SC2016 # every snippet is eval'd inside the sourced shell
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
SELFHOST="${SELFHOST_UNDER_TEST:-$here/selfhost}"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/selfhost-layout-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
fails=0

for f in proxd vmm-a vmm-b factor-a; do printf '%s\n' "$f" >"$tmp/$f"; done

# drive <scenario> <bash snippet>: run the snippet with selfhost sourced as a
# Linux seat. `resolve` follows links like /proc/self/exe; `beside_daemon`
# names the directory the daemon looks in. Sets OUT and STATUS.
drive() {
  mkdir -p "$tmp/$1/home"
  OUT="$(SELFHOST_HOME="$tmp/$1/home" SELFHOST_ARTIFACT='' SELFHOST_ARTIFACT_REF='' \
    SELFHOST_ARTIFACT_TAG='' FIX="$tmp" "$BASH" -c '
      source "$1"; shift
      OS=Linux; BUILT="$FIX/proxd"; TEST_CLIENT="$FIX/none"; HELPER_BUILT="$FIX/none"
      FACTOR_BUILT="$FIX/none"
      mkdir -p "$BIN_DIR"
      resolve() {
        local p="$1" t
        while [ -L "$p" ]; do
          t="$(readlink "$p")"
          case "$t" in /*) p="$t" ;; *) p="$(dirname "$p")/$t" ;; esac
        done
        printf "%s" "$p"
      }
      beside_daemon() { dirname "$(resolve "$CURRENT")"; }
      eval "$1"' _ "$SELFHOST" "$2" 2>&1)"
  STATUS=$?
}
verdict() { # <name> <ok|msg>
  if [ "$2" = ok ]; then printf 'PASS  %s\n' "$1"
  else
    printf 'FAIL  %s (%s)\n' "$1" "$2"; fails=$((fails + 1))
    while IFS= read -r l; do printf '    | %s\n' "$l"; done <<<"$OUT"
  fi
}
# expect <name> <needle>: the snippet ends by echoing RESULT=<...>.
expect() {
  if [ "$STATUS" -ne 0 ]; then verdict "$1" "exit $STATUS"
  elif ! grep -Fxq -- "$2" <<<"$OUT"; then verdict "$1" "missing: $2"
  else verdict "$1" ok; fi
}

# A bundle with a VMM: it lands beside the daemon the service resolves, and no
# copy or alias is left in bin/.
drive vmm-beside-daemon '
  ARTIFACT_STAMP=aaaa1111; FIRECRACKER_BUILT="$FIX/vmm-a"
  s="$(stamp)"; point_current "$s"
  d="$(beside_daemon)"
  [ "$d" = "$BUILDS_DIR/aaaa1111" ] || { echo "daemon dir: $d"; exit 1; }
  [ -x "$d/firecracker" ] || { echo "no executable VMM beside the daemon"; exit 1; }
  [ -e "$BIN_DIR/firecracker-aaaa1111" ] && { echo "a VMM copy in bin/"; exit 1; }
  [ -e "$BIN_DIR/firecracker" ] && { echo "a bin/firecracker alias"; exit 1; }
  echo "RESULT=$(cat "$d/firecracker")"'
expect vmm-beside-daemon 'RESULT=vmm-a'

# A source build, or a bundle from before 2026-10-01: no VMM anywhere, so the
# daemon falls back to config.toml / PATH rather than another build's VMM.
drive no-vmm '
  ARTIFACT_STAMP=bbbb2222; FIRECRACKER_BUILT=""
  s="$(stamp)"; point_current "$s"
  d="$(beside_daemon)"
  [ -e "$d/firecracker" ] && { echo "a VMM in the build dir"; exit 1; }
  [ -e "$BIN_DIR/firecracker" ] && { echo "a bin/firecracker alias"; exit 1; }
  echo RESULT=none'
expect no-vmm 'RESULT=none'

# A FLAT build (no build directory: its proxd-<stamp> is a file in bin/) keeps
# its bin/firecracker-<stamp> and the alias, so a rollback to it still finds
# its own VMM; moving forward to a builds/ install drops the alias.
drive flat-rollback '
  printf "flat\n" >"$BIN_DIR/proxd-flat0001"
  cp "$FIX/vmm-b" "$BIN_DIR/firecracker-flat0001"
  point_current "$BIN_DIR/proxd-flat0001"
  d="$(beside_daemon)"
  [ "$d" = "$BIN_DIR" ] || { echo "flat daemon dir: $d"; exit 1; }
  flat="$(cat "$(resolve "$d/firecracker")")"
  ARTIFACT_STAMP=cccc3333; FIRECRACKER_BUILT="$FIX/vmm-a"
  point_current "$(stamp)"
  [ -e "$BIN_DIR/firecracker" ] && { echo "alias kept past the flat build"; exit 1; }
  echo "RESULT=$flat/$(cat "$(beside_daemon)/firecracker")"'
expect flat-rollback 'RESULT=vmm-b/vmm-a'

# prune retires a build's VMM with its daemon: the build directory goes whole,
# and an old flat build's bin/firecracker-<stamp> goes with its proxd-<stamp>.
drive prune '
  KEEP=1
  printf "flat\n" >"$BIN_DIR/proxd-flat0002"
  cp "$FIX/vmm-b" "$BIN_DIR/firecracker-flat0002"
  touch -h -t 202601010000 "$BIN_DIR/proxd-flat0002"
  ARTIFACT_STAMP=dddd0001; FIRECRACKER_BUILT="$FIX/vmm-a"
  old="$(stamp)"; touch -h -t 202601020000 "$old"
  ARTIFACT_STAMP=dddd0002
  new="$(stamp)"; point_current "$new"
  prune >/dev/null
  for gone in "$BUILDS_DIR/dddd0001" "$old" "$BIN_DIR/proxd-flat0002" "$BIN_DIR/firecracker-flat0002"; do
    [ -e "$gone" ] && { echo "not pruned: $gone"; exit 1; }
  done
  echo "RESULT=$(cat "$(beside_daemon)/firecracker")"'
expect prune 'RESULT=vmm-a'

# A bundle with the YubiKey helper: it lands beside the daemon the service
# resolves, executable, and nothing of it in bin/; the macOS helper is not
# staged on Linux.
drive factor-beside-daemon '
  ARTIFACT_STAMP=eeee0001; FACTOR_BUILT="$FIX/factor-a"; HELPER_BUILT="$FIX/proxd"
  s="$(stamp)"; point_current "$s"
  d="$(beside_daemon)"
  [ -x "$d/proxenos-factor" ] || { echo "no executable helper beside the daemon"; exit 1; }
  [ -e "$d/proxenos-approval" ] && { echo "the macOS helper staged on Linux"; exit 1; }
  ls "$BIN_DIR" | grep -q factor && { echo "a helper copy in bin/"; exit 1; }
  echo "RESULT=$(cat "$d/proxenos-factor")"'
expect factor-beside-daemon 'RESULT=factor-a'

# A bundle from before gortyn/7.2b, or a source build without pcsc-lite
# (FACTOR_BUILT empty): no helper, and stamp says so.
drive no-factor '
  ARTIFACT_STAMP=eeee0002; FACTOR_BUILT=""
  s="$(stamp)"; point_current "$s"
  [ -e "$(beside_daemon)/proxenos-factor" ] && { echo "a helper in the build dir"; exit 1; }
  echo RESULT=none'
expect no-factor 'RESULT=none'
grep -q "carries no proxenos-factor" <<<"$OUT" \
  && verdict no-factor-is-said ok || verdict no-factor-is-said "no warning that the build has no helper"

# prune retires the helper with its daemon: the build directory goes whole.
drive factor-prune '
  KEEP=1
  ARTIFACT_STAMP=eeee0003; FACTOR_BUILT="$FIX/factor-a"
  old="$(stamp)"; touch -h -t 202601010000 "$old"
  ARTIFACT_STAMP=eeee0004
  new="$(stamp)"; point_current "$new"
  prune >/dev/null
  [ -e "$BUILDS_DIR/eeee0003" ] && { echo "not pruned: $BUILDS_DIR/eeee0003"; exit 1; }
  echo "RESULT=$(cat "$(beside_daemon)/proxenos-factor")"'
expect factor-prune 'RESULT=factor-a'

# One unreferenced stamp, two installs (every dirty tree at a sha stamps
# `<sha>-dirty`): the second build carries no YubiKey helper and no VMM, so
# neither of the first build's may stay beside its proxd. Current and lkg
# stamps are protected separately below.
drive same-stamp-drops-stale '
  ARTIFACT_STAMP=ffff0001-dirty; FACTOR_BUILT="$FIX/factor-a"; FIRECRACKER_BUILT="$FIX/vmm-a"
  stamp >/dev/null
  FACTOR_BUILT=""; FIRECRACKER_BUILT=""
  point_current "$(stamp)"
  d="$(beside_daemon)"
  [ "$d" = "$BUILDS_DIR/ffff0001-dirty" ] || { echo "daemon dir: $d"; exit 1; }
  [ -e "$d/proxenos-factor" ] && { echo "the earlier build'"'"'s helper stayed"; exit 1; }
  [ -e "$d/firecracker" ] && { echo "the earlier build'"'"'s VMM stayed"; exit 1; }
  echo RESULT=none'
expect same-stamp-drops-stale 'RESULT=none'

# The same for the macOS approval helper, sourced as a Darwin seat whose
# codesign step is a stub (the row is about the build dir, not signing).
drive same-stamp-drops-stale-approval '
  OS=Darwin; ARTIFACT_SIGNED=""; REPO_ROOT="$FIX/repo"
  mkdir -p "$REPO_ROOT/scripts"
  printf "#!/bin/sh\nexit 0\n" >"$REPO_ROOT/scripts/codesign-proxd-macos.sh"
  chmod +x "$REPO_ROOT/scripts/codesign-proxd-macos.sh"
  ARTIFACT_STAMP=ffff0002-dirty; HELPER_BUILT="$FIX/factor-a"
  stamp >/dev/null
  [ -e "$BUILDS_DIR/ffff0002-dirty/proxenos-approval" ] || { echo "the first build has no helper"; exit 1; }
  HELPER_BUILT="$FIX/none"
  point_current "$(stamp)"
  [ -e "$BUILDS_DIR/ffff0002-dirty/proxenos-approval" ] && { echo "the earlier build'"'"'s helper stayed"; exit 1; }
  echo RESULT=none'
expect same-stamp-drops-stale-approval 'RESULT=none'

# A failed update must leave current's bytes alone. A dirty rebuild shares
# its stamp with the running build; refuse before copying or smoke, rather
# than replace the helper the old daemon will resolve at its next ask.
drive same-stamp-refuses-current '
  ARTIFACT_STAMP=ffff0003-dirty; FACTOR_BUILT="$FIX/factor-a"
  point_current "$(stamp)"
  require_os() { :; }; ensure_dirs() { :; }; ensure_config() { :; }
  acquire() { BUILT="$FIX/vmm-b"; FACTOR_BUILT=""; }
  smoke() { touch "$SELFHOST_HOME/smoked"; return 1; }
  svc_restart() { echo "unexpected service restart"; exit 1; }
  # Run outside an OR-list so selfhost retains its production errexit
  # semantics; testing the function itself with `||` disables them in Bash.
  cmd_update & job=$!
  rc=0; wait "$job" || rc=$?
  [ "$rc" -ne 0 ] || { echo "update accepted a current stamp"; exit 1; }
  [ "$(cat "$CURRENT")" = proxd ] || { echo "current daemon overwritten"; exit 1; }
  [ "$(cat "$(beside_daemon)/proxenos-factor")" = factor-a ] || { echo "current helper changed"; exit 1; }
  [ ! -e "$SELFHOST_HOME/smoked" ] || { echo "reached smoke before refusing"; exit 1; }
  echo RESULT=preserved'
expect same-stamp-refuses-current 'RESULT=preserved'

# A candidate can also collide with the promoted rollback target while a
# different build is current. Preserve that recovery set, including helper
# and provenance, before stamp installs any file or removes a stale helper.
drive same-stamp-refuses-lkg '
  ARTIFACT_STAMP=ffff0004-dirty; FACTOR_BUILT="$FIX/factor-a"
  old="$(stamp)"; ln -sfn "$old" "$LKG"
  cp "$old.origin" "$SELFHOST_HOME/old-origin"
  ARTIFACT_STAMP=ffff0005; point_current "$(stamp)"
  ARTIFACT_STAMP=ffff0004-dirty; BUILT="$FIX/vmm-b"; FACTOR_BUILT=""
  rc=0; (stamp) || rc=$?
  [ "$rc" -ne 0 ] || { echo "stamp accepted the rollback target"; exit 1; }
  [ "$(cat "$LKG")" = proxd ] || { echo "rollback daemon overwritten"; exit 1; }
  [ "$(cat "$BUILDS_DIR/ffff0004-dirty/proxenos-factor")" = factor-a ] || { echo "rollback helper changed"; exit 1; }
  cmp "$old.origin" "$SELFHOST_HOME/old-origin" || { echo "rollback provenance changed"; exit 1; }
  echo RESULT=preserved'
expect same-stamp-refuses-lkg 'RESULT=preserved'

if [ "$fails" -ne 0 ]; then echo "test-selfhost-layout: $fails row(s) FAILED"; exit 1; fi
echo 'test-selfhost-layout: every row PASSED'
