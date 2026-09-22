#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for watch-pr-checks.sh's verdict, with a PATH-shimmed `gh`.
# The watcher accepts a head, so each way it could say "green" early is a row:
# a sweep that sees only the lanes that exist so far (dependent jobs appear
# once queued), a bucket it does not know, `cancel`, and a PR whose workflow
# runs have not been found yet, a lane cancelled and re-run, runs gh cannot
# read, and a head that moves mid-sweep. Each fake poll serves the next
# checks/runs file; the last one repeats. Registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/watch-pr-checks-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"

# Only the calls the watcher makes; anything else is a loud failure. `--jq` is
# gh's, so the fake answers with what the filter would have printed.
cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
case "$*" in
  'pr view 1 --json comments '*) exit 0 ;;
  'pr view 1 --json mergeable,mergeStateStatus '*) echo 'MERGEABLE/CLEAN' ;;
  'pr view 1 --json headRefOid '*)
    # A scenario's `heads` file is the head each successive read returns
    # (the last one repeats); without one the head never moves.
    if [ -e "$FAKE/heads" ]; then
      n=$(( $(cat "$FAKE/headreads" 2>/dev/null || echo 0) + 1 )); echo "$n" >"$FAKE/headreads"
      sed -n "$(( n < $(wc -l <"$FAKE/heads") ? n : $(wc -l <"$FAKE/heads") ))p" "$FAKE/heads"
    else
      echo 'abc123'
    fi ;;
  'pr checks 1'*)
    n=$(( $(cat "$FAKE/polls") + 1 )); echo "$n" >"$FAKE/polls"
    f="$FAKE/checks.$n"; [ -e "$f" ] || f="$(ls "$FAKE"/checks.* | sort -t. -k2 -n | tail -1)"
    cat "$f" ;;
  'run list --commit '*)
    if [ -e "$FAKE/runfail" ]; then echo 'unknown flag: --commit' >&2; exit 1; fi
    n="$(cat "$FAKE/polls")"; f="$FAKE/runs.$((n + 1))"
    [ -e "$f" ] || f="$(ls "$FAKE"/runs.* | sort -t. -k2 -n | tail -1)"
    cat "$f" ;;
  *) echo "fake gh: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
chmod +x "$tmp/bin/gh"

fails=0
# row <name> <expected exit> <expected polls> <output needle>, after the
# scenario's checks.N / runs.N files are written into "$tmp/$name". runs.N
# answers the run-list query made just before poll N's checks.
row() {
  local name="$1" want_exit="$2" want_polls="$3" needle="$4" out status polls pid verdict=PASS
  local fake="$tmp/$name"
  echo 0 >"$fake/polls"
  PATH="$tmp/bin:$PATH" FAKE="$fake" "$here/watch-pr-checks.sh" 1 --interval 0 >"$fake/out" 2>&1 &
  pid=$!
  # A watcher that never decides is a failed row, not a hung table. The
  # killer is reaped with the row, so it cannot outlive it and hit a recycled
  # pid.
  ( sleep 20; kill "$pid" 2>/dev/null ) &
  killer=$!
  wait "$pid"; status=$?
  kill "$killer" 2>/dev/null; wait "$killer" 2>/dev/null
  out="$(cat "$fake/out")"; polls="$(cat "$fake/polls")"
  if [ "$status" -ne "$want_exit" ]; then verdict="FAIL (exit $status, expected $want_exit)"
  elif [ "$polls" -ne "$want_polls" ]; then verdict="FAIL (decided at poll $polls, expected $want_polls)"
  elif ! grep -Fq -- "$needle" <<<"$out"; then verdict="FAIL (missing: $needle)"
  fi
  printf '%s  %s\n' "$verdict" "$name"
  if [ "$verdict" != PASS ]; then fails=$((fails + 1)); sed 's/^/    | /' <<<"$out"; fi
}
scenario() { mkdir -p "$tmp/$1"; }
put() { printf "$3" >"$tmp/$1/$2"; }

T=$'\t'
scenario all-green
put all-green checks.1 "preflight${T}pass${T}SUCCESS${T}u\nlinux${T}pass${T}SUCCESS${T}u\n"
put all-green runs.1 "completed${T}CI\n"
row all-green 0 1 'all lanes green'

scenario a-red-lane
put a-red-lane checks.1 "preflight${T}pass${T}SUCCESS${T}u\nlinux${T}fail${T}FAILURE${T}https://x/linux\n"
put a-red-lane runs.1 "completed${T}CI\n"
row a-red-lane 1 1 'https://x/linux'

# Only preflight exists yet and it has passed: nothing is pending, but the run
# is still going. The watcher must wait for the lanes that appear next.
scenario preflight-only
put preflight-only checks.1 "preflight${T}pass${T}SUCCESS${T}u\n"
put preflight-only checks.2 "preflight${T}pass${T}SUCCESS${T}u\nlinux${T}pass${T}SUCCESS${T}u\n"
put preflight-only runs.1 "in_progress${T}CI\n"
put preflight-only runs.2 "completed${T}CI\n"
row preflight-only 0 2 'linux'

scenario late-red-after-preflight
put late-red-after-preflight checks.1 "preflight${T}pass${T}SUCCESS${T}u\n"
put late-red-after-preflight checks.2 "preflight${T}pass${T}SUCCESS${T}u\nwindows${T}fail${T}FAILURE${T}https://x/win\n"
put late-red-after-preflight runs.1 "queued${T}CI\n"
put late-red-after-preflight runs.2 "completed${T}CI\n"
row late-red-after-preflight 1 2 'https://x/win'

scenario cancelled-lane
put cancelled-lane checks.1 "preflight${T}pass${T}SUCCESS${T}u\nlinux${T}cancel${T}CANCELLED${T}https://x/c\n"
put cancelled-lane runs.1 "completed${T}CI\n"
row cancelled-lane 1 1 'https://x/c'

scenario unknown-bucket
put unknown-bucket checks.1 "preflight${T}pass${T}SUCCESS${T}u\nlinux${T}mystery${T}STARTUP_FAILURE${T}https://x/m\n"
put unknown-bucket runs.1 "completed${T}CI\n"
row unknown-bucket 1 1 'mystery'

# Checks are all green but no workflow run is visible for the head yet (the
# run list lags): not yet a verdict.
scenario runs-not-found-yet
put runs-not-found-yet checks.1 "preflight${T}pass${T}SUCCESS${T}u\nlinux${T}pass${T}SUCCESS${T}u\n"
put runs-not-found-yet runs.1 ""
put runs-not-found-yet runs.2 "completed${T}CI\n"
row runs-not-found-yet 0 2 'all lanes green'

# A lane cancelled (a newer run on the same head replaced it) and re-run
# green: the verdict is the last sweep's, not a sticky early failure.
scenario cancelled-then-replaced
put cancelled-then-replaced checks.1 "preflight${T}pass${T}SUCCESS${T}u\nreview${T}cancel${T}CANCELLED${T}https://x/r1\n"
put cancelled-then-replaced checks.2 "preflight${T}pass${T}SUCCESS${T}u\nreview${T}pass${T}SUCCESS${T}https://x/r2\n"
put cancelled-then-replaced runs.1 "in_progress${T}review\n"
put cancelled-then-replaced runs.2 "completed${T}review\n"
row cancelled-then-replaced 0 2 'all lanes green'

# Runs that cannot be read end the watch with 2, never a silent wait: the
# third failed read exits before a third lane read.
scenario runs-unreadable
put runs-unreadable checks.1 "preflight${T}pass${T}SUCCESS${T}u\n"
put runs-unreadable runs.1 ""
put runs-unreadable runfail ""
row runs-unreadable 2 2 'cannot read the workflow runs'

# A push lands between the run read and the lane read: head A's runs are
# finished, but the lanes read are head B's first one. No verdict until one
# head's runs and lanes agree.
scenario head-moves
put head-moves heads "aaaa\nbbbb\n"
put head-moves checks.1 "preflight${T}pass${T}SUCCESS${T}u\n"
put head-moves checks.2 "preflight${T}pass${T}SUCCESS${T}u\n"
put head-moves checks.3 "preflight${T}pass${T}SUCCESS${T}u\nlinux${T}pass${T}SUCCESS${T}u\n"
put head-moves runs.1 "completed${T}CI\n"
put head-moves runs.2 "in_progress${T}CI\n"
put head-moves runs.3 "completed${T}CI\n"
row head-moves 0 3 'the head moved'

if [ "$fails" -ne 0 ]; then echo "test-watch-pr-checks: $fails row(s) FAILED"; exit 1; fi
echo 'test-watch-pr-checks: every row PASSED'
