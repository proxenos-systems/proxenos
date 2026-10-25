#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The real gate.sh avf tier and the real fleet-lock.sh in a throwaway tree,
# with fake cargo, cargo-nextest, uname and the warm/codesign helpers: no Rust
# build and no VM. The fake suite appends `start <id>` / `end <id>` to one log,
# so two suites that overlapped interleave there. The lock dir is the table's
# own (PROXENOS_AVF_LOCK_DIR), never the real /tmp/proxenos-macdev.lock.d.
# Registered in panoptest.toml.
#
# Rows:
#   1. two gate.sh avf at once on macOS   → the second waits; the suites never overlap
#   2. gate.sh avf inside the same lock   → runs at once (the push-inside-the-lock rule)
#   3. the lock held by someone else      → exit 75 after the wait, the suite never ran
#   4. a red suite under the lock         → exit 1, the lock released
#   5. a Linux host                       → no lock taken (runs while it is held)
#   6. FLEET_LOCK=0 on macOS              → runs while it is held (the bypass)
#   7. gate.sh full with PROXENOS_LIVE_AVF_TESTS set, held by another
#                                         → 75 before any step ran (also when set to 0:
#                                           the tests count it as on)
#   8. gate.sh full without it, held      → takes no lock (its steps run)
#   9. a failing mktemp (a full or unwritable temp root), for this table AND for
#      `fleet-lock.sh --self-test`        → nonzero exit, the caller's cwd untouched
#      (`cd "$(mktemp -d)"` would make it the temp dir the EXIT trap deletes)
set -uo pipefail
src="$(cd "$(dirname "$0")/.." && pwd -P)"

# Two steps, each checked: `cd "$(mktemp -d)"` on a failed mktemp is `cd ""`,
# which succeeds in place, and the EXIT trap would then delete the caller's cwd.
t="$(mktemp -d)" && [ -n "$t" ] && [ -d "$t" ] || { echo "gate-avf-lock-table: mktemp -d failed" >&2; exit 2; }
t="$(cd "$t" && pwd -P)" || { echo "gate-avf-lock-table: cannot enter $t" >&2; exit 2; }
holder=""
# shellcheck disable=SC2329  # invoked by the trap below
cleanup() {
  [ -z "$holder" ] || kill "$holder" 2>/dev/null || true
  rm -rf "$t"
}
trap cleanup EXIT
tree="$t/tree"
mkdir -p "$t/bin" "$tree/scripts" "$tree/tools/fleet"
cp "$src/scripts/gate.sh" "$tree/scripts/"
cp "$src/tools/fleet/fleet-lock.sh" "$tree/tools/fleet/"
printf '#!/bin/sh\nexit 0\n' >"$tree/scripts/warm-macos-test-binaries.sh"
printf '#!/bin/sh\nexit 0\n' >"$tree/scripts/codesign-proxd-macos.sh"

# shellcheck disable=SC2016  # the shims' bodies expand when a shim runs
printf '#!/bin/sh\ncase "$1" in -m) echo arm64 ;; *) cat "%s/os" ;; esac\n' "$t" >"$t/bin/uname"
printf '#!/bin/sh\nexit 0\n' >"$t/bin/cargo-nextest"
cat >"$t/bin/cargo" <<'EOF'
#!/usr/bin/env bash
echo "$*" >>"$FAKE_CALLS"
case "$*" in
  'nextest run --workspace --no-run '*) exit 0 ;;
  'nextest list '*)
    echo '{"rust-binaries":{"proxenos-sandbox":{"binary-path":"/fake/a"},"proxenos-sandbox::integration":{"binary-path":"/fake/b"}}}' ;;
  'nextest run --workspace --success-output immediate '*)
    echo "start $FAKE_ID" >>"$FAKE_LOG"
    sleep "${FAKE_SLEEP:-0}"
    echo "end $FAKE_ID" >>"$FAKE_LOG"
    exit "${FAKE_RC:-0}" ;;
  *) echo "fake cargo: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
chmod +x "$t/bin"/* "$tree/scripts"/*.sh

export PATH="$t/bin:$PATH"
export FAKE_LOG="$t/suite.log" FAKE_CALLS="$t/calls.log" PROXENOS_AVF_LOCK_DIR="$t/macdev.lock.d"
unset FLEET_LOCK FLEET_LOCK_DIR FLEET_LOCK_WAIT FLEET_LOCK_HELD_DIRS FAKE_RC FAKE_SLEEP PROXENOS_LIVE_AVF_TESTS
lock="$PROXENOS_AVF_LOCK_DIR"
gate="$tree/scripts/gate.sh"
echo Darwin >"$t/os"

fail=0
row() { # $1 label, $2 want, $3 got
  if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: want '$2', got '$3'"; fail=1; fi
}
log() { tr '\n' ' ' <"$FAKE_LOG" | sed 's/ $//'; }
wait_for() { # $1 a test expression; up to 10 s; its status is the expression's at the end
  local spin=0
  while ! eval "$1" && [ "$spin" -lt 100 ]; do sleep 0.1; spin=$((spin + 1)); done
  eval "$1"
}
hold() { # a third party holds the lock for $1 seconds
  "$tree/tools/fleet/fleet-lock.sh" --lock-dir "$lock" --wait 0 --name third-party -- sleep "$1" >/dev/null 2>&1 &
  holder=$!
  # shellcheck disable=SC2016  # evaluated by wait_for
  wait_for '[ -f "$lock/pid" ]'
}
unhold() { kill "$holder" 2>/dev/null; wait "$holder" 2>/dev/null; holder=""; }

# 1. Two suites at once: A holds the lock for 3 s, B starts while it does.
: >"$FAKE_LOG"
FAKE_ID=A FAKE_SLEEP=3 "$gate" avf >"$t/a.out" 2>&1 &
a=$!
# A that never reached its suite is a setup failure, not an order one: B would
# then take the free lock first and the order row would blame the lock.
a_started=no
# shellcheck disable=SC2016  # evaluated by wait_for
wait_for 'grep -q "start A" "$FAKE_LOG"' && a_started=yes
row "1 setup: A reached its suite within 10 s" yes "$a_started"
if [ "$a_started" = yes ]; then
  rc_b=0; FAKE_ID=B FLEET_LOCK_WAIT=30 "$gate" avf >"$t/b.out" 2>&1 || rc_b=$?
  rc_a=0; wait "$a" || rc_a=$?
  row "1 two at once → the suites run one after the other" "start A end A start B end B" "$(log)"
  row "1 … both pass" "0 0" "$rc_a $rc_b"
  row "1 … the second said it waited" yes "$(grep -q 'is held; waiting' "$t/b.out" && echo yes || echo no)"
else
  echo "void 1 the order rows: A never started, so they would blame the lock for a slow host"
  wait "$a" || true
fi
row "1 … the lock is released" no "$([ -d "$lock" ] && echo yes || echo no)"
row "1 … the overridden lock dir is said aloud" yes \
  "$(grep -q 'PROXENOS_AVF_LOCK_DIR=.*moves the lock' "$t/a.out" && echo yes || echo no)"

# 2. Inside the lock already (the hook under a push wrapped in it), one shell
#    below the holder's child, as the hook is.
: >"$FAKE_LOG"
rc=0
# shellcheck disable=SC2016  # $0 belongs to the inner bash
FAKE_ID=C FLEET_LOCK_WAIT=3 "$tree/tools/fleet/fleet-lock.sh" --lock-dir "$lock" --wait 0 \
  --name 'git push' -- bash -c '"$0" avf; exit $?' "$gate" >"$t/c.out" 2>&1 || rc=$?
row "2 inside the same lock → runs at once" "0 start C end C" "$rc $(log)"

# 3. Held by someone else past the wait: refused, and the suite never ran.
: >"$FAKE_LOG"
hold 20
rc=0; FAKE_ID=D FLEET_LOCK_WAIT=2 "$gate" avf >"$t/d.out" 2>&1 || rc=$?
row "3 held by another → 75, no suite" "75 " "$rc $(log)"
unhold

# 4. A red suite under the lock.
: >"$FAKE_LOG"
rc=0; FAKE_ID=E FAKE_RC=1 "$gate" avf >"$t/e.out" 2>&1 || rc=$?
row "4 a red suite → 1, the lock released" "1 start E end E no" \
  "$rc $(log) $([ -d "$lock" ] && echo yes || echo no)"

# 5. Linux: the tier takes no lock.
: >"$FAKE_LOG"
echo Linux >"$t/os"
hold 20
rc=0; FAKE_ID=F FLEET_LOCK_WAIT=2 "$gate" avf >"$t/f.out" 2>&1 || rc=$?
row "5 Linux → no lock, runs while it is held" "0 start F end F" "$rc $(log)"
unhold
echo Darwin >"$t/os"

# 6. The bypass.
: >"$FAKE_LOG"
hold 20
rc=0; FAKE_ID=G FLEET_LOCK=0 FLEET_LOCK_WAIT=2 "$gate" avf >"$t/g.out" 2>&1 || rc=$?
row "6 FLEET_LOCK=0 → runs while it is held" "0 start G end G" "$rc $(log)"
unhold

# 7. The whole gate with AVF on runs the same VMs: it waits for the same lock,
#    and refuses before its first step. The fake cargo counts every call.
hold 30
: >"$FAKE_CALLS"
rc=0; PROXENOS_LIVE_AVF_TESTS=1 FLEET_LOCK_WAIT=2 "$gate" full >"$t/h.out" 2>&1 || rc=$?
row "7 full with AVF on, held → 75 before any step" "75 0" "$rc $(grep -c . "$FAKE_CALLS")"
rc=0; PROXENOS_LIVE_AVF_TESTS=0 FLEET_LOCK_WAIT=2 "$gate" fast >"$t/i.out" 2>&1 || rc=$?
row "7 … fast with it set to 0 (still on for the tests) → 75" "75 0" "$rc $(grep -c . "$FAKE_CALLS")"

# 8. Without it the full gate takes no lock: its steps run (and fail here,
#    against a fake cargo and a bare tree), never 75.
rc=0; FLEET_LOCK_WAIT=2 "$gate" full >"$t/j.out" 2>&1 || rc=$?
row "8 full without AVF, held → no lock, its steps ran" "not-75 ran" \
  "$([ "$rc" = 75 ] && echo 75 || echo not-75) $([ -s "$FAKE_CALLS" ] && echo ran || echo none)"
unhold

# 9. A failing mktemp, shimmed on PATH (BSD `mktemp -d` with no template
#    ignores a missing TMPDIR, so a bad TMPDIR alone cannot reach this on macOS).
#    Each script runs from a sentinel dir; the inner table skips this row.
if [ -z "${GATE_AVF_LOCK_TABLE_INNER:-}" ]; then
  mkdir -p "$t/badbin"
  printf '#!/bin/sh\nexit 1\n' >"$t/badbin/mktemp"
  chmod +x "$t/badbin/mktemp"
  for who in table self-test; do
    sentinel="$t/sentinel-$who"
    mkdir -p "$sentinel/keep"
    : >"$sentinel/keep/file"
    case "$who" in
      table) cmd=("$src/scripts/gate-avf-lock-table.sh") ;;
      self-test) cmd=("$src/tools/fleet/fleet-lock.sh" --self-test) ;;
    esac
    rc=0
    (cd "$sentinel" && PATH="$t/badbin:$PATH" GATE_AVF_LOCK_TABLE_INNER=1 "${cmd[@]}") \
      >"$t/k-$who.out" 2>&1 || rc=$?
    row "9 a failing mktemp, the $who → nonzero, its cwd untouched" "nonzero kept" \
      "$([ "$rc" != 0 ] && echo nonzero || echo zero) $([ -f "$sentinel/keep/file" ] && echo kept || echo gone)"
  done
fi

if [ "$fail" = 0 ]; then echo "gate-avf-lock-table: OK"; else
  for f in "$t"/*.out; do echo "----- $(basename "$f")"; cat "$f"; done
fi
exit "$fail"
