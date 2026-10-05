#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for selfhost's wait on a restarted daemon (wait_daemon_healthy).
# proxd answers /healthz only after it has verified the whole audit chain, and
# on 2026-10-05 that took 16 s for 1,248,095 entries: the fixed 15 s window
# rolled back a healthy update and pointed at proxd.err.log, which launchd
# leaves empty. Each row checks the wait outlasts a slow boot, says what the
# daemon is doing while it waits, and on a timeout shows the log proxd writes.
#
# selfhost is SOURCED (it stops before its dispatch when not executed). The
# clock is virtual: `sleep` advances bash's SECONDS by one, so a row covers
# minutes of waiting in well under a second, and `http_code` answers 200 from
# a given poll on (a counter file, since it runs in a command substitution).
# The rows keep selfhost's own HEALTH_WAIT_SECS. Registered in panoptest.toml.
# shellcheck disable=SC2016 # every snippet is eval'd inside the sourced shell
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
SELFHOST="${SELFHOST_UNDER_TEST:-$here/selfhost}"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/selfhost-health-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
fails=0

# The daemon's log as proxd writes it to a terminal-less file: tracing's ANSI
# colours around the level. 25 numbered lines, so a 20-line tail is countable.
esc="$(printf '\033')"
for i in $(seq 1 25); do
  printf '2026-10-05T20:32:%02d.000000Z %s[32m INFO%s[0m proxd: boot line %d\n' \
    "$i" "$esc" "$esc" "$i"
done >"$tmp/daemon.log"
STRIPPED_LAST='2026-10-05T20:32:25.000000Z  INFO proxd: boot line 25'

# drive <scenario> <os> <first 200 poll> <bash snippet>: run the snippet with
# selfhost sourced as an <os> seat whose daemon answers 200 from poll <n> on
# (0 = never). On Darwin the log is proxd.out.log and proxd.err.log holds a
# sentinel; on Linux `journalctl` serves the same log. Sets OUT and STATUS.
drive() {
  mkdir -p "$tmp/$1/home/logs"
  cp "$tmp/daemon.log" "$tmp/$1/home/logs/proxd.out.log"
  echo 'ERR-LOG-SENTINEL: launchd stderr, never written by proxd' >"$tmp/$1/home/logs/proxd.err.log"
  echo 0 >"$tmp/$1/polls"
  OUT="$(SELFHOST_HOME="$tmp/$1/home" SELFHOST_ARTIFACT='' SELFHOST_ARTIFACT_REF='' \
    SELFHOST_ARTIFACT_TAG='' FIX="$tmp" ROW="$tmp/$1" UP_AT="$3" WANT_OS="$2" "$BASH" -c '
      source "$1"; shift
      OS="$WANT_OS"
      sleep() { SECONDS=$((SECONDS + 1)); }
      http_code() {
        local n; n=$(($(cat "$ROW/polls") + 1)); echo "$n" >"$ROW/polls"
        if [ "$UP_AT" -gt 0 ] && [ "$n" -ge "$UP_AT" ]; then echo 200; else echo 000; fi
      }
      journalctl() {
        [ "$*" = "--user -u $UNIT -n ${5:-} --no-pager -o cat" ] || { echo "unexpected journalctl $*"; return 99; }
        tail -n "$5" "$FIX/daemon.log"
      }
      eval "$1"' _ "$SELFHOST" "$4" 2>&1)"
  STATUS=$?
}
verdict() { # <name> <ok|msg>
  if [ "$2" = ok ]; then printf 'PASS  %s\n' "$1"
  else
    printf 'FAIL  %s (%s)\n' "$1" "$2"; fails=$((fails + 1))
    while IFS= read -r l; do printf '    | %s\n' "$l"; done <<<"$OUT"
  fi
}
WAIT='if wait_daemon_healthy "proxd t3st"; then echo RC=0; else echo "RC=$?"; fi'
progress() { grep -c 'still waiting for proxd t3st (' <<<"$OUT"; }
# check <name> <rc> <min progress lines> <with tail: yes|no>
check() {
  local n
  n="$(progress)"
  if [ "$STATUS" -ne 0 ]; then verdict "$1" "exit $STATUS"; return; fi
  if ! grep -Fxq "RC=$2" <<<"$OUT"; then verdict "$1" "want RC=$2"; return; fi
  if [ "$n" -lt "$3" ]; then verdict "$1" "$n progress line(s), want >= $3"; return; fi
  if [ "$3" -gt 0 ] && [ "$(grep -cF "s): $STRIPPED_LAST" <<<"$OUT")" -ne "$n" ]; then
    verdict "$1" "a progress line lacks the colour-stripped last log line"; return
  fi
  if grep -q 'ERR-LOG-SENTINEL\|unexpected journalctl' <<<"$OUT"; then
    verdict "$1" "read the wrong log"; return
  fi
  if [ "$4" = yes ]; then
    if ! grep -q 'did not answer /healthz within' <<<"$OUT"; then verdict "$1" "no timeout warning"; return; fi
    for i in $(seq 6 25); do
      grep -Fxq "    2026-10-05T20:32:$(printf %02d "$i").000000Z  INFO proxd: boot line $i" <<<"$OUT" \
        || { verdict "$1" "tail lacks stripped line $i"; return; }
    done
    if grep -q 'boot line 5$' <<<"$OUT"; then verdict "$1" "tail longer than 20 lines"; return; fi
  elif grep -q 'did not answer /healthz' <<<"$OUT"; then
    verdict "$1" "timeout warning on a healthy daemon"; return
  fi
  verdict "$1" ok
}

# A daemon that is up at once: no progress lines, no warning.
drive prompt-boot Darwin 1 "$WAIT"
check prompt-boot 0 0 no

# A boot of 40 s, past both old windows (15 s update/rollback, 30 s install):
# the wait outlasts it and says every 5 s what the daemon last logged.
drive slow-boot-macos Darwin 41 "$WAIT"
check slow-boot-macos 0 7 no

# The same on a Linux seat, whose log is the user unit's journal.
drive slow-boot-linux Linux 41 "$WAIT"
check slow-boot-linux 0 7 no

# A daemon that never answers: the wait gives up with rc 1 and shows the last
# 20 lines of the log proxd writes, never launchd's empty stderr file.
drive never-healthy-macos Darwin 0 "$WAIT"
check never-healthy-macos 1 1 yes

drive never-healthy-linux Linux 0 "$WAIT"
check never-healthy-linux 1 1 yes

if [ "$fails" -ne 0 ]; then echo "test-selfhost-health-wait: $fails row(s) FAILED"; exit 1; fi
echo 'test-selfhost-health-wait: every row PASSED'
