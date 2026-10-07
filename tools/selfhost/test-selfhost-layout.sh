#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for where selfhost stages a Linux bundle's Firecracker VMM.
# proxd looks for `firecracker` beside its RESOLVED executable (on Linux
# /proc/self/exe follows every link), and since gortyn/6.1 that is the build's
# own directory: current -> proxd-<stamp> -> builds/<stamp>/proxd. A VMM left in
# bin/ is never found there, the daemon falls back to PATH, and the micro-VM
# tier drops off with no error, so each row resolves the daemon's directory the
# way the kernel does and looks for the VMM beside it.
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

for f in proxd vmm-a vmm-b; do printf '%s\n' "$f" >"$tmp/$f"; done

# drive <scenario> <bash snippet>: run the snippet with selfhost sourced as a
# Linux seat. `resolve` follows links like /proc/self/exe; `beside_daemon`
# names the directory the daemon looks in. Sets OUT and STATUS.
drive() {
  mkdir -p "$tmp/$1/home"
  OUT="$(SELFHOST_HOME="$tmp/$1/home" SELFHOST_ARTIFACT='' SELFHOST_ARTIFACT_REF='' \
    SELFHOST_ARTIFACT_TAG='' FIX="$tmp" "$BASH" -c '
      source "$1"; shift
      OS=Linux; BUILT="$FIX/proxd"; TEST_CLIENT="$FIX/none"; HELPER_BUILT="$FIX/none"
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

if [ "$fails" -ne 0 ]; then echo "test-selfhost-layout: $fails row(s) FAILED"; exit 1; fi
echo 'test-selfhost-layout: every row PASSED'
