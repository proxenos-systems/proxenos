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
  cmd_update >"$SELFHOST_HOME/update.out" 2>&1 & job=$!
  rc=0; wait "$job" || rc=$?
  cat "$SELFHOST_HOME/update.out"
  [ "$rc" -ne 0 ] || { echo "update accepted a current stamp"; exit 1; }
  # Any earlier failure in cmd_update also exits nonzero with nothing touched;
  # only the refusal text proves the guard in stamp() stopped it.
  grep -Fq "refusing to overwrite build ffff0003-dirty" "$SELFHOST_HOME/update.out" \
    || { echo "update failed without the same-stamp refusal"; exit 1; }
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
  rc=0; (stamp) >"$SELFHOST_HOME/stamp.out" 2>&1 || rc=$?
  cat "$SELFHOST_HOME/stamp.out"
  [ "$rc" -ne 0 ] || { echo "stamp accepted the rollback target"; exit 1; }
  # As above: an earlier failure in stamp() would leave these files alone too.
  grep -Fq "refusing to overwrite build ffff0004-dirty" "$SELFHOST_HOME/stamp.out" \
    || { echo "stamp failed without the same-stamp refusal"; exit 1; }
  [ "$(cat "$LKG")" = proxd ] || { echo "rollback daemon overwritten"; exit 1; }
  [ "$(cat "$BUILDS_DIR/ffff0004-dirty/proxenos-factor")" = factor-a ] || { echo "rollback helper changed"; exit 1; }
  cmp "$old.origin" "$SELFHOST_HOME/old-origin" || { echo "rollback provenance changed"; exit 1; }
  echo RESULT=preserved'
expect same-stamp-refuses-lkg 'RESULT=preserved'

# An install whose daemon never answers has already made the build current and
# lkg, so the guard above refuses a re-run of install that resolves to it. The
# error must say what a re-run does, name each install step that did not run
# (the updater only when the bundle carries one, as install_updater decides),
# each costly route with the source it needs, the hand steps with the test
# client that exists, and end on a short line with the next step that works.
# The re-run is refused as the error says, and the another-build route runs
# every skipped step.
# install_unhealthy <name> <kind: yes = a bundle with an updater and a client |
# no = a bundle with neither | source = a source build> <the steps that did not
# run> <the source the routes need> <what else a re-run may resolve to>
# <the client the hand steps name | none>
install_unhealthy() {
  local why=ok h="$tmp/$1/home" hand plain
  drive "$1" '
    eval "real_$(declare -f install_updater)"
    KIND='"$2"'; ARTIFACT_STAMP=ffff0006; mkdir -p "$SELFHOST_HOME/bundle" "$SELFHOST_HOME/checkout"
    if [ "$KIND" = yes ]; then
      printf "#!/bin/sh\n" >"$SELFHOST_HOME/bundle/selfhost"
      printf "#!/bin/sh\n" >"$SELFHOST_HOME/bundle/proxenos-test-client"
      chmod +x "$SELFHOST_HOME/bundle/proxenos-test-client"
    fi
    require_os() { :; }; ensure_dirs() { :; }; ensure_config() { :; }
    acquire() {
      if [ "$KIND" = source ]; then TEST_CLIENT="$SELFHOST_HOME/checkout/proxenos-test-client"
      else ARTIFACT_DIR="$SELFHOST_HOME/bundle"; TEST_CLIENT="$ARTIFACT_DIR/proxenos-test-client"; fi
    }
    # The source row creates its client after stamp has looked for it: the one
    # order that leaves no alias, so the hand steps fall back to TEST_CLIENT as
    # register_backend does.
    smoke() {
      [ "$KIND" != source ] || { printf "#!/bin/sh\n" >"$TEST_CLIENT"; chmod +x "$TEST_CLIENT"; }
    }
    svc_up() { :; }; wait_daemon_healthy() { return 1; }
    PHASE=""
    install_updater() { echo install_updater >>"$SELFHOST_HOME/ran$PHASE"; }
    register_backend() { echo register_backend >>"$SELFHOST_HOME/ran$PHASE"; }
    assert_seeded_recipe() { echo assert_seeded_recipe >>"$SELFHOST_HOME/ran$PHASE"; }
    cmd_status() { echo cmd_status >>"$SELFHOST_HOME/ran$PHASE"; }
    cmd_install >"$SELFHOST_HOME/install.out" 2>&1 & job=$!
    rc=0; wait "$job" || rc=$?
    cat "$SELFHOST_HOME/install.out"
    [ "$rc" -ne 0 ] || { echo "install succeeded with an unhealthy daemon"; exit 1; }
    [ ! -e "$SELFHOST_HOME/ran" ] || { echo "ran after the health failure: $(cat "$SELFHOST_HOME/ran")"; exit 1; }
    [ "$(link_sha "$CURRENT")/$(link_sha "$LKG")" = ffff0006/ffff0006 ] \
      || { echo "current/lkg: $(link_sha "$CURRENT")/$(link_sha "$LKG")"; exit 1; }
    # The message and the real install_updater agree on the updater.
    acquire; ( real_install_updater ) >/dev/null 2>&1
    named=no; grep -Fq "(install_updater)" "$SELFHOST_HOME/install.out" && named=yes
    installed=no; [ ! -e "$BIN_DIR/selfhost" ] || installed=yes
    [ "$named" = "$installed" ] \
      || { echo "the error names the updater: $named, install_updater installs one: $installed"; exit 1; }
    cmd_install >"$SELFHOST_HOME/again.out" 2>&1 & job=$!
    rc=0; wait "$job" || rc=$?
    cat "$SELFHOST_HOME/again.out"
    [ "$rc" -ne 0 ] && grep -Fq "refusing to overwrite build ffff0006" "$SELFHOST_HOME/again.out" \
      || { echo "a re-run of install was not refused by the same-stamp guard"; exit 1; }
    # The costly route the error names: another build, then this one again,
    # with a daemon that answers, runs every skipped step for this build.
    wait_daemon_healthy() { return 0; }
    PHASE=-other ARTIFACT_STAMP=ffff0007 cmd_install >"$SELFHOST_HOME/other.out" 2>&1 & job=$!
    rc=0; wait "$job" || rc=$?
    [ "$rc" -eq 0 ] || { cat "$SELFHOST_HOME/other.out"; echo "installing another build failed"; exit 1; }
    PHASE=-again cmd_install >"$SELFHOST_HOME/back.out" 2>&1 & job=$!
    rc=0; wait "$job" || rc=$?
    [ "$rc" -eq 0 ] || { cat "$SELFHOST_HOME/back.out"; echo "installing this build again failed"; exit 1; }
    [ "$(link_sha "$CURRENT")/$(tr "\n" " " <"$SELFHOST_HOME/ran-again")" = "ffff0006/install_updater register_backend assert_seeded_recipe cmd_status " ] \
      || { echo "the route did not run the skipped steps for ffff0006"; exit 1; }
    echo RESULT=refused'
  if [ "$6" = none ]; then
    hand="do the steps by hand with a proxenos-test-client from a checkout or another bundle (none was installed with build ffff0006): register any SELFHOST_BACKENDS lines with 'proxenos-test-client --state-dir $h/state backend register <line>' (tools/selfhost/README.md, Backends), and check that 'proxenos-test-client --state-dir $h/state recipe list' shows claude-code"
  else
    hand="do the steps by hand: register any SELFHOST_BACKENDS lines with '$6 --state-dir $h/state backend register <line>' (tools/selfhost/README.md, Backends), and check that '$6 --state-dir $h/state recipe list' shows claude-code"
  fi
  # selfhost colours its prefixes; the whole-line check reads them stripped.
  # shellcheck disable=SC2001 # an ANSI pattern needs sed, not ${//}
  plain="$(sed $'s/\x1b\\[[0-9;]*m//g' <<<"$OUT")"
  if [ "$STATUS" -ne 0 ]; then why="exit $STATUS"
  elif ! grep -Fxq RESULT=refused <<<"$OUT"; then why="missing: RESULT=refused"
  elif ! grep -Fq -- "these install steps did not run: $3" <<<"$OUT"; then why="the skipped steps are not named as: $3"
  elif ! grep -Fq -- "a re-run of 'selfhost install' is refused while it resolves to build ffff0006 (it is current and lkg); one that resolves to another build ($5) is not refused for that reason and installs that build instead" <<<"$OUT"; then
    why="what a re-run does is not said exactly"
  elif ! grep -Fq -- "no selfhost command runs the skipped steps for build ffff0006 without deleting state or moving current and lkg, and both routes that do need $4" <<<"$OUT" \
    || ! grep -Fq -- "route 1: 'selfhost uninstall --purge' then 'selfhost install' deletes $h, state included, and any updater at $h/bin/selfhost with it (run that install from another copy of selfhost)" <<<"$OUT" \
    || ! grep -Fq -- "route 2: 'selfhost install' of another build and then of ffff0006 again moves current and lkg twice" <<<"$OUT"; then
    why="the routes that run the skipped steps are not named exactly"
  elif ! grep -Fq -- "$hand" <<<"$OUT"; then why="the hand steps do not name the client that exists ($6)"
  elif [ "$2" = yes ] && ! grep -Fq -- "the bundle's updater comes with the next successful 'selfhost update --from' a newer bundle" <<<"$OUT"; then
    why="the updater's next source is not named"
  elif ! grep -Fxq -- "[selfhost] ERROR: install stopped. Fix the cause, then run 'selfhost stop' and 'selfhost start' to restart build ffff0006, and 'selfhost status' to confirm it" <<<"$plain"; then
    why="the error line is not the next step alone"
  elif grep -Fq -- "re-run 'selfhost install'" <<<"$OUT"; then why="advises the re-run the guard refuses"
  fi
  verdict "$1" "$why"
}
SKIPPED="registering SELFHOST_BACKENDS (register_backend), and checking for the seeded claude-code recipe (assert_seeded_recipe)"
AGAIN_BUNDLE="this build's bundle again (the same --from; 'latest' and 'branch:' may since name a newer build)"
OTHER_BUNDLE="another bundle, or --from 'latest' or 'branch:' once either names a newer build"
install_unhealthy install-unhealthy-names-skips yes \
  "installing the bundle's updater at $tmp/install-unhealthy-names-skips/home/bin/selfhost (install_updater), $SKIPPED" \
  "$AGAIN_BUNDLE" "$OTHER_BUNDLE" "$tmp/install-unhealthy-names-skips/home/bin/test-client"
install_unhealthy install-unhealthy-no-updater no "$SKIPPED" "$AGAIN_BUNDLE" "$OTHER_BUNDLE" none
install_unhealthy install-unhealthy-source-build source "$SKIPPED" "this checkout, still at ffff0006" \
  "a new commit, or the tree turning clean or dirty" "$tmp/install-unhealthy-source-build/home/checkout/proxenos-test-client"

# The smoke boots a candidate as an installed seat runs it: the default
# credential backend, never the test-only memory one (a later change takes it
# out of builds that do not ask for it), with the backend doctor skipped so an
# empty state dir reaches no keychain, and the IPC socket pinned to the
# throwaway dir. The real smoke() runs against a stub proxd that records what
# it was given; wait_http_200 is the one function replaced, to wait for that
# record instead of a port.
mkdir -p "$tmp/smoke-rec"
cat >"$tmp/stub-proxd" <<'EOF'
#!/bin/sh
printf '%s\n' "$@" >"$SMOKE_REC/args"
printf '%s\n' "${XDG_RUNTIME_DIR-unset}" >"$SMOKE_REC/runtime"
printf '%s\n' "${TMPDIR-unset}" >"$SMOKE_REC/tmpdir"
printf '%s\n' "${PROXENOS_SKIP_BACKEND_DOCTOR-unset}" >"$SMOKE_REC/skip"
exec sleep 30
EOF
chmod +x "$tmp/stub-proxd"
SMOKE_REC="$tmp/smoke-rec" drive smoke-default-backend '
  wait_http_200() {
    local i
    for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
      [ -s "$SMOKE_REC/skip" ] && return 0; sleep 0.25
    done
    return 1
  }
  smoke "$FIX/stub-proxd" || { echo "smoke returned non-zero"; exit 1; }
  grep -Eq -- "^--backend(=|\$)" "$SMOKE_REC/args" && { echo "the smoke passed --backend"; exit 1; }
  grep -Fxq -- memory "$SMOKE_REC/args" && { echo "the smoke asked for the memory backend"; exit 1; }
  [ "$(cat "$SMOKE_REC/skip")" = 1 ] || { echo "PROXENOS_SKIP_BACKEND_DOCTOR is $(cat "$SMOKE_REC/skip"), not 1"; exit 1; }
  state="$(grep -Fx -A1 -- --state-dir "$SMOKE_REC/args" | tail -n 1)"
  [ -n "$state" ] && [ "$(cat "$SMOKE_REC/runtime")" = "$state" ] \
    || { echo "XDG_RUNTIME_DIR is not the smoke'"'"'s throwaway state dir"; exit 1; }
  [ "$(cat "$SMOKE_REC/tmpdir")" = "$state" ] \
    || { echo "TMPDIR is not the smoke'"'"'s throwaway state dir"; exit 1; }
  listen="$(grep -Fx -A1 -- --http-listen "$SMOKE_REC/args" | tail -n 1)"
  [ "$listen" = "127.0.0.1:$SMOKE_PORT" ] \
    || { echo "the smoke listens on $listen, not 127.0.0.1:$SMOKE_PORT"; exit 1; }
  echo RESULT=default-backend'
expect smoke-default-backend 'RESULT=default-backend'

# A candidate that asks for the key it made in its state dir passes, and so does
# one from before the key; one whose key does not open it fails. The key is in
# no argument of curl. The real wait_http_200 and http_code run here.
cat >"$tmp/stub-keyed-proxd" <<'EOF'
#!/usr/bin/env python3
import http.server, os, sys
state = sys.argv[sys.argv.index("--state-dir") + 1]
port = int(sys.argv[sys.argv.index("--http-listen") + 1].rsplit(":", 1)[1])
mode = os.environ["SMOKE_MODE"]
if mode != "before-the-key":
    with open(os.path.join(state, "http-listen.key"), "w") as f:
        f.write("pxk_stub\n")
want = {"asks": "Bearer pxk_stub", "other-key": "Bearer pxk_other"}.get(mode)
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        ok = self.path == "/v1/models" and self.headers.get("Authorization") == want
        self.send_response(200 if ok else 401)
        self.end_headers()
    def log_message(self, *args):
        pass
http.server.HTTPServer(("127.0.0.1", port), Handler).serve_forever()
EOF
chmod +x "$tmp/stub-keyed-proxd"
drive smoke-with-the-key '
  SMOKE_PORT=18648
  curl() { printf "%s\n" "$@" >>"$FIX/smoke-curl-args"; command curl "$@"; }
  for mode in asks before-the-key; do
    SMOKE_MODE=$mode smoke "$FIX/stub-keyed-proxd" || { echo "the smoke failed: $mode"; exit 1; }
  done
  SMOKE_MODE=other-key smoke "$FIX/stub-keyed-proxd" && { echo "the smoke passed with another key"; exit 1; }
  grep -q -- "/v1/models" "$FIX/smoke-curl-args" || { echo "curl was not recorded"; exit 1; }
  grep -q pxk_ "$FIX/smoke-curl-args" && { echo "the key is in the arguments of curl"; exit 1; }
  echo RESULT=keyed'
expect smoke-with-the-key 'RESULT=keyed'

# A smoke port something already answers on is refused before the candidate
# boots: its failed HTTP bind only warns, so the occupant would answer for it.
# The occupant here serves a 200 at /v1/models, so a smoke that boots anyway
# reads it and passes; the row also checks the stub proxd never started.
mkdir -p "$tmp/smoke-busy-rec" "$tmp/smoke-busy-www/v1"
printf '{}\n' >"$tmp/smoke-busy-www/v1/models"
SMOKE_REC="$tmp/smoke-busy-rec" drive smoke-refuses-a-busy-port '
  SMOKE_PORT=18646
  python3 -I -m http.server --bind 127.0.0.1 --directory "$FIX/smoke-busy-www" "$SMOKE_PORT" \
    >/dev/null 2>&1 &
  srv=$!
  trap '"'"'kill "$srv" 2>/dev/null'"'"' EXIT
  wait_http_200 "http://127.0.0.1:$SMOKE_PORT/v1/models" 5 \
    || { echo "the occupant never answered on $SMOKE_PORT"; exit 1; }
  smoke "$FIX/stub-proxd" && { echo "the smoke passed on a port something already answers on"; exit 1; }
  [ -e "$SMOKE_REC/args" ] && { echo "the smoke booted the candidate on a busy port"; exit 1; }
  echo RESULT=refused'
expect smoke-refuses-a-busy-port 'RESULT=refused'

# A listener that accepts and never answers is refused too: only a refused
# connection reads as a free port. The listener binds before it says ready,
# and the kernel completes the connection from its backlog, so the probe's
# request waits out its 3 s and reads no answer.
mkdir -p "$tmp/smoke-silent-rec"
cat >"$tmp/silent-listener.py" <<'EOF'
import socket, sys, time
s = socket.socket()
s.bind(("127.0.0.1", int(sys.argv[1])))
s.listen(8)
open(sys.argv[2], "w").close()
time.sleep(60)
EOF
SMOKE_REC="$tmp/smoke-silent-rec" drive smoke-refuses-a-silent-listener '
  SMOKE_PORT=18647
  python3 -I "$FIX/silent-listener.py" "$SMOKE_PORT" "$FIX/silent-ready" >/dev/null 2>&1 &
  srv=$!
  trap '"'"'kill "$srv" 2>/dev/null'"'"' EXIT
  for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    [ -e "$FIX/silent-ready" ] && break; sleep 0.25
  done
  [ -e "$FIX/silent-ready" ] || { echo "the listener never bound $SMOKE_PORT"; exit 1; }
  smoke "$FIX/stub-proxd" && { echo "the smoke passed on a port a silent listener holds"; exit 1; }
  [ -e "$SMOKE_REC/args" ] && { echo "the smoke booted the candidate beside a silent listener"; exit 1; }
  echo RESULT=refused'
expect smoke-refuses-a-silent-listener 'RESULT=refused'

if [ "$fails" -ne 0 ]; then echo "test-selfhost-layout: $fails row(s) FAILED"; exit 1; fi
echo 'test-selfhost-layout: every row PASSED'
