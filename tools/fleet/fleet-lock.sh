#!/usr/bin/env bash
# Serialize HEAVY work on a shared fleet box — an advisory, cooperative lock.
#
# tools/fleet/README.md used to say "don't run two full gates on the same box at
# once" and leave it there. On 2026-08-19 a mutation sweep started beside two
# running gates took odin to load 109; sshd could not fork, and the box was
# unreachable for ~35 minutes. Prose is not a mechanism. This is the mechanism.
#
#   fleet-lock.sh [--wait SEC] [--eta MIN] [--name NAME] [--lock-dir D] -- CMD...
#   fleet-lock.sh --self-test          # prove the lock actually engages
#
# WHO DECIDES WHAT IS HEAVY: the caller does, by choosing to invoke this at all.
# `ls`, `grep`, `git status`, reading a log — never wrap those; making light
# commands queue behind a 40-minute gate is worse than the contention it avoids.
# Wrap the things that saturate the box: a full gate, a cargo build, a podman
# image build, a mutation sweep, an FC live arm. `remote-gate` wraps itself
# because it is heavy by definition.
#
# WHY THE LOCK LIVES ON THE REMOTE: a local trap in `remote-gate` cannot release
# a lock on another box, and a client that dies runs no trap at all. Acquire,
# run and release therefore all happen inside one remote command, in this
# script, with a trap that fires on exit and on INT/TERM/HUP.
#
# THE LOCK LIVES AS LONG AS THE WRAPPED PROCESS GROUP: the command runs in a
# process group of its own; INT/TERM/HUP to this wrapper go to that whole group,
# and the lock is released only once the group is empty, after a signal or a
# normal exit alike. A process that leaves the group (setsid, or nextest's
# per-test groups, which nextest stops itself on these signals) is not waited for.
# Two costs of the separate group: a wrapped command that prompts on the
# terminal stops, and the run waits silently until a signal, which the wrapper
# CONT-backs (owed t9/09); and a SIGKILL to the caller's group kills only the
# wrapper; the work keeps the lock until it ends.
#
# WHY `mkdir`: it is the one filesystem primitive that is atomic and portable
# (`flock(1)` is absent on macOS, and tells you nothing about WHO holds the lock
# — which is exactly what was missing at 03:00). The lock is a DIRECTORY; the
# holder's identity is written into it immediately after the atomic step, so
# acquisition stays a single syscall.
#
# DEGRADED, NEVER FAILING — but contention is not degradation:
#   * if the lock MECHANISM cannot work (unwritable lock root, no `mkdir`), this
#     warns loudly on stderr and RUNS THE COMMAND ANYWAY. A broken lock must not
#     become a broken fleet.
#   * if the lock is genuinely HELD and the wait expires, that is a real answer,
#     not a malfunction: it refuses with exit 75 (EX_TEMPFAIL) and prints who
#     holds it. Piling on is what wedged the box.
#   Exit 75 is chosen so a caller can distinguish contention from a red gate
#   (gate.sh exits 1). Every other exit code is the wrapped command's own.
#
# NESTED, NOT SELF-DEADLOCKED: a command already running inside the lock may
# reach a second acquire of the SAME lock (a `git push` wrapped in the mac-dev
# lock whose pre-push hook runs `gate.sh avf`, which takes it too). Without a
# rule that inner acquire sees a live holder and waits out its own parent. So
# it runs straight through, taking and releasing nothing, when BOTH hold: the
# holder exported this lock dir to its child (FLEET_LOCK_HELD_DIRS), AND the
# lock's recorded wrapper or child pid is this process or an ancestor of it.
# The marker alone could be inherited stale; the ancestry alone could be a
# recycled pid. A different lock dir is acquired as usual.
#
# Env knobs (all optional): FLEET_LOCK=0 bypasses entirely; FLEET_LOCK_DIR,
# FLEET_LOCK_WAIT, FLEET_LOCK_ETA, FLEET_LOCK_NAME, FLEET_LOCK_STALE_GRACE.
# FLEET_LOCK_HELD_DIRS is set BY this script for its child; never set it.

set -euo pipefail

SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)/$(basename "${BASH_SOURCE[0]}")"

LOCK_DIR="${FLEET_LOCK_DIR:-/tmp/proxenos-fleet.lock.d}"
WAIT_SECS="${FLEET_LOCK_WAIT:-3600}"
ETA_MINS="${FLEET_LOCK_ETA:-0}"
LOCK_NAME="${FLEET_LOCK_NAME:-}"
# A lock directory with no `pid` file yet is a holder caught between its mkdir
# and its first write — a window of milliseconds. Anything still pid-less after
# the grace period is wreckage (a `kill -9` between the two, a full disk).
STALE_GRACE="${FLEET_LOCK_STALE_GRACE:-30}"
POLL_SECS=5
EX_TEMPFAIL=75

# Best effort: under `set -e` a write to a terminal that hung up (EIO) would
# otherwise end the script, on the signal path in the middle of a release.
say()  { printf 'fleet-lock: %s\n' "$*" >&2 || true; }
warn() { printf 'fleet-lock: WARNING: %s\n' "$*" >&2 || true; }

# The whole header comment, however long it grows: a fixed line range cut it
# mid-sentence once the header gained a paragraph.
usage() {
  awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$SELF"
  exit "${1:-0}"
}

# --- portability shims ------------------------------------------------------
# Every one of these is reached for on BOTH macOS (the self-test lane) and Linux
# (the box that actually contends), and GNU and BSD disagree about all three.

now() { date +%s; }

# Epoch -> RFC 3339 UTC. GNU wants `-d @N`, BSD wants `-r N`; BSD's `-d` means
# "set the DST flag" and takes a different argument, so it fails rather than
# lying. Neither form is a repo precedent — every other `date` call in tools/
# and scripts/ is bare epoch seconds — so the shim is written out here once.
utc() {
  date -u -d "@$1" +'%Y-%m-%dT%H:%M:%SZ' 2>/dev/null && return 0
  date -u -r "$1"  +'%Y-%m-%dT%H:%M:%SZ' 2>/dev/null && return 0
  printf 'epoch:%s\n' "$1"
}

# mtime of a path, or empty if it cannot be read. Empty means "do not judge".
mtime_of() {
  stat -c %Y "$1" 2>/dev/null && return 0
  stat -f %m "$1" 2>/dev/null && return 0
  printf ''
}

# A token that changes across reboots, so a recycled PID cannot impersonate a
# holder that died when the box went down. "unknown" disables the check rather
# than guessing — a false stale-break is worse than a missed one.
boot_id() {
  if [ -r /proc/sys/kernel/random/boot_id ]; then
    cat /proc/sys/kernel/random/boot_id
  elif sysctl -n kern.boottime >/dev/null 2>&1; then
    sysctl -n kern.boottime 2>/dev/null | tr -d ' \n'
  else
    printf 'unknown'
  fi
}

# Does PID exist? `ps -p` and NOT `kill -0`: kill(2) returns EPERM for a process
# owned by another user, which is indistinguishable from ESRCH here and would
# make us call a live holder dead.
pid_alive() {
  [ -n "${1:-}" ] || return 1
  case "$1" in (*[!0-9]*) return 1 ;; esac
  ps -p "$1" >/dev/null 2>&1 && return 0
  kill -0 "$1" 2>/dev/null && return 0
  return 1
}

# Does any process remain in process group PGID? The wrapped command runs in
# its own group (pgid = the published child pid), and a group outlives its
# leader: a grandchild orphaned by a killed child is reparented but stays in it.
# `ps` first for the same reason as pid_alive: kill(2) says EPERM for another
# user's process (a setuid helper inside a gate), which would read as empty.
# A zombie is not a member: under a pid 1 that never reaps (a container's
# `sleep infinity`) it would hold the group, and the lock, forever. On Linux
# `kill -0` counts zombies (macOS refuses a zombie-only group with EPERM), so it
# answers only when `ps` cannot be read at all.
group_alive() {
  case "${1:-}" in (''|*[!0-9]*) return 1 ;; esac
  group_ps="$(ps -A -o pgid=,stat= 2>/dev/null)" || group_ps=''
  if [ -n "$group_ps" ]; then
    printf '%s\n' "$group_ps" | awk -v g="$1" '$1 == g && $2 !~ /^Z/ { found = 1 } END { exit !found }'
    return
  fi
  kill -0 -- "-$1" 2>/dev/null
}

read_field() { [ -r "$LOCK_DIR/$1" ] && head -n 1 "$LOCK_DIR/$1" 2>/dev/null || printf ''; }

# One spelling per lock: macOS's /tmp is a symlink to /private/tmp, and the
# nesting rule compares paths as strings. A parent that cannot be entered
# keeps the path as given (the degraded case decides what happens next).
canon_dir() {
  canon_parent="$(cd "$(dirname "$1")" 2>/dev/null && pwd -P)" || { printf '%s' "$1"; return 0; }
  [ "$canon_parent" = / ] && canon_parent=''
  printf '%s/%s' "$canon_parent" "$(basename "$1")"
}

# Is PID this process or one of its ancestors? This process counts: a
# command the lock's child `exec`s IS the child pid, and `gate.sh` execs this
# script in turn.
is_self_or_ancestor() {
  case "${1:-}" in (''|*[!0-9]*) return 1 ;; esac
  anc_pid="$$"
  anc_hops=0
  while [ "$anc_hops" -lt 64 ]; do
    [ "$anc_pid" = "$1" ] && return 0
    [ "$anc_pid" -gt 1 ] || return 1
    anc_pid="$(ps -o ppid= -p "$anc_pid" 2>/dev/null | tr -d ' ')"
    case "$anc_pid" in (''|*[!0-9]*) return 1 ;; esac
    anc_hops=$((anc_hops + 1))
  done
  return 1
}

# The nesting rule (header) has two halves, the ancestry and the marker.
held_by_ancestor() {
  [ -d "$LOCK_DIR" ] || return 1
  NEST_HOLDER="$(read_field pid)"
  is_self_or_ancestor "$NEST_HOLDER" && return 0
  NEST_HOLDER="$(read_field child_pid)"
  is_self_or_ancestor "$NEST_HOLDER" && return 0
  return 1
}
marker_names_lock() {
  case ":${FLEET_LOCK_HELD_DIRS:-}:" in (*":$LOCK_DIR:"*) return 0 ;; esac
  return 1
}

show_holder() {
  if [ -r "$LOCK_DIR/info" ]; then
    sed 's/^/    /' "$LOCK_DIR/info" >&2
  else
    printf '    (no holder blurb — the lock was taken but never described)\n' >&2
  fi
}

# For a LIVE holder only (the busy and timed-out messages). A holder whose
# client vanished (a remote gate whose laptop slept, whose VPN dropped, or whose
# ssh was killed -9) gets no signal on the box and holds the lock until its
# command ends by itself; nothing here can tell that from a live gate, so say
# how to look.
show_holder_check() {
  check_pid="$(read_field pid)"
  [ -n "$check_pid" ] || return 0
  check_child="$(read_field child_pid)"
  printf '    check it: ps -o pid,ppid,lstart,args -p %s\n' "$check_pid" >&2
  [ -z "$check_child" ] \
    || printf '              pgrep -l -g %s   (the wrapped command and its process group)\n' "$check_child" >&2
  printf '    a holder whose client vanished (laptop asleep, VPN dropped, ssh killed -9) keeps the lock\n' >&2
  printf '    until its command ends on its own. Its owner can stop it with kill -TERM %s:\n' "$check_pid" >&2
  printf '    the wrapper stops the whole group, then releases.\n' >&2
}

# --- staleness --------------------------------------------------------------
# Returns 0 when the existing lock is provably abandoned. Every uncertain case
# answers "not stale": we would rather wait for a lock nobody holds than break
# one somebody does.
is_stale() {
  is_stale_pid="$(read_field pid)"
  is_stale_child="$(read_field child_pid)"
  is_stale_boot="$(read_field boot)"

  if [ -z "$is_stale_pid" ]; then
    is_stale_mt="$(mtime_of "$LOCK_DIR")"
    [ -n "$is_stale_mt" ] || return 1
    [ "$(( $(now) - is_stale_mt ))" -gt "$STALE_GRACE" ] || return 1
    STALE_WHY="no pid file after ${STALE_GRACE}s — the holder died between mkdir and its first write"
    return 0
  fi

  is_stale_boot_now="$(boot_id)"
  if [ -n "$is_stale_boot" ] && [ "$is_stale_boot" != unknown ] \
     && [ "$is_stale_boot_now" != unknown ] && [ "$is_stale_boot" != "$is_stale_boot_now" ]; then
    STALE_WHY="taken before the last reboot (pid ${is_stale_pid} is from a previous boot)"
    return 0
  fi

  pid_alive "$is_stale_pid" && return 1
  pid_alive "$is_stale_child" && return 1
  # A SIGKILLed wrapper whose child has also gone can still leave the heavy
  # work running further down the child's process group (nextest, a VM).
  group_alive "$is_stale_child" && return 1

  if [ -z "$is_stale_child" ] && [ -e "$LOCK_DIR/child_pending" ]; then
    is_stale_child_mt="$(mtime_of "$LOCK_DIR/child_pending")"
    [ -n "$is_stale_child_mt" ] || return 1
    [ "$(( $(now) - is_stale_child_mt ))" -gt "$STALE_GRACE" ] || return 1
  fi

  STALE_WHY="holder pid ${is_stale_pid} and wrapped child ${is_stale_child:-<unpublished>} (and its process group) are gone"
  return 0
}

# Break an abandoned lock. Serialized behind its OWN mkdir lock, and the
# staleness judgement is RE-MADE inside that critical section, because between
# one waiter deciding "stale" and acting on it a different waiter can have
# legitimately acquired: without the recheck, waiter B would delete waiter A's
# live lock and both would believe they held it. The pid-less grace period is
# what makes the recheck sufficient — a fresh acquirer writes its pid in
# milliseconds, so it can never look pid-less-and-old.
break_stale() {
  break_lock="${LOCK_DIR}.breaker"
  if ! mkdir "$break_lock" 2>/dev/null; then
    # Someone else is breaking, or a breaker died holding it. Sweep only a
    # breaker that is older than any real break could take, then let the next
    # poll retry; never race a live breaker.
    break_mt="$(mtime_of "$break_lock")"
    if [ -n "$break_mt" ] && [ "$(( $(now) - break_mt ))" -gt 60 ]; then
      rm -rf "$break_lock" 2>/dev/null || true
    fi
    return 1
  fi

  break_rc=1
  if is_stale; then
    say "BREAKING an abandoned lock at ${LOCK_DIR}: ${STALE_WHY}"
    show_holder
    rm -rf "${LOCK_DIR}.stale" 2>/dev/null || true
    # Rename out of the way first: after this the path is free even if the
    # recursive delete is slow or partially fails.
    if mv "$LOCK_DIR" "${LOCK_DIR}.stale" 2>/dev/null; then
      rm -rf "${LOCK_DIR}.stale" 2>/dev/null || true
      break_rc=0
    else
      warn "could not move ${LOCK_DIR} aside; leaving it alone"
    fi
  fi
  rmdir "$break_lock" 2>/dev/null || true
  return "$break_rc"
}

# --- acquire / release ------------------------------------------------------
HELD=0
RELEASED=0

release() {
  [ "$HELD" = 1 ] || return 0
  [ "$RELEASED" = 0 ] || return 0
  # RELEASED is set only once the release is done: a signal that ends this
  # process part-way through (the main path drops its traps before releasing)
  # leaves the EXIT trap's call to finish the job, not to skip it.
  # The lock is simply gone — a stale-breaker moved it aside and nobody has
  # taken the path since, or something cleaned /tmp. Nothing to release and
  # nothing surprising to say about it.
  [ -d "$LOCK_DIR" ] || { RELEASED=1; return 0; }
  # Only remove a lock we still own. If a stale-breaker took ours away and
  # another holder now owns the path, deleting it would hand the box to two
  # processes at once.
  # `read`, not `$(read_field pid)`: after a failed write to a hung-up terminal,
  # bash 3.2 keeps the text buffered and a command substitution's subshell
  # flushes it into its own output (adversarial read, 2026-10-21).
  release_pid=''
  read -r release_pid 2>/dev/null < "$LOCK_DIR/pid" || true
  if [ "$release_pid" = "$$" ]; then
    rm -rf "$LOCK_DIR" 2>/dev/null || true
  else
    warn "not releasing ${LOCK_DIR}: it is no longer ours (pid ${release_pid} != $$)"
  fi
  RELEASED=1
}

# Write identity into the lock we just won. `pid` FIRST and by itself: it is
# what every other process uses to tell a live holder from wreckage, and the
# grace period that covers this window is measured from here.
describe() {
  printf '%s\n' "$$"          > "$LOCK_DIR/pid"
  printf '%s\n' "$(boot_id)"  > "$LOCK_DIR/boot"
  printf '%s\n' "$START_EPOCH" > "$LOCK_DIR/started"
  : > "$LOCK_DIR/child_pending"
  {
    printf 'holder:   %s\n' "$LOCK_NAME"
    printf 'host:     %s\n' "${HOSTNAME:-$(uname -n 2>/dev/null || echo '?')}"
    printf 'user:     %s\n' "${USER:-$(id -un 2>/dev/null || echo '?')}"
    printf 'pid:      %s\n' "$$"
    printf 'started:  %s\n' "$(utc "$START_EPOCH")"
    if [ "$ETA_MINS" -gt 0 ] 2>/dev/null; then
      printf 'eta:      %s  (a %s-minute estimate, not a promise)\n' \
        "$(utc "$(( START_EPOCH + ETA_MINS * 60 ))")" "$ETA_MINS"
      printf '%s\n' "$(( START_EPOCH + ETA_MINS * 60 ))" > "$LOCK_DIR/eta"
    else
      printf 'eta:      unknown (holder gave no --eta)\n'
    fi
    printf 'command:  %s\n' "$CMD_DESC"
  } > "$LOCK_DIR/info"
}

# 0 = acquired, 1 = timed out, 2 = mechanism unusable (caller degrades).
acquire() {
  acquire_deadline="$(( START_EPOCH + WAIT_SECS ))"
  acquire_announced=0
  acquire_last_note="$START_EPOCH"

  while :; do
    if mkdir "$LOCK_DIR" 2>/dev/null; then
      HELD=1
      describe
      return 0
    fi

    # mkdir can fail for reasons that have nothing to do with contention — an
    # unwritable /tmp, a read-only filesystem. Contention means the path EXISTS.
    if [ ! -d "$LOCK_DIR" ]; then
      warn "cannot create ${LOCK_DIR} and it does not exist — the lock is unusable here"
      return 2
    fi

    if is_stale && break_stale; then
      continue
    fi

    if [ "$acquire_announced" = 0 ]; then
      acquire_announced=1
      if [ "$WAIT_SECS" -le 0 ]; then
        say "${LOCK_DIR} is held and --wait is 0 — refusing without waiting."
      else
        say "${LOCK_DIR} is held; waiting up to ${WAIT_SECS}s for the box to come free."
      fi
      show_holder
      show_holder_check
    fi

    acquire_now="$(now)"
    if [ "$acquire_now" -ge "$acquire_deadline" ]; then
      return 1
    fi
    if [ "$(( acquire_now - acquire_last_note ))" -ge 60 ]; then
      acquire_last_note="$acquire_now"
      say "still waiting — $(( acquire_now - START_EPOCH ))s elapsed, $(( acquire_deadline - acquire_now ))s left"
    fi
    # Never sleep past the deadline: a plain `sleep $POLL_SECS` makes a
    # `--wait 2` refuse after 5s, which reads as the lock ignoring its own bound.
    acquire_nap="$POLL_SECS"
    [ "$(( acquire_deadline - acquire_now ))" -lt "$acquire_nap" ] \
      && acquire_nap="$(( acquire_deadline - acquire_now ))"
    [ "$acquire_nap" -lt 1 ] && acquire_nap=1
    sleep "$acquire_nap"
  done
}

# --- self-test --------------------------------------------------------------
# Same shape as ios/tools/assert-bounded-egress.sh: PASS/FAIL reporters over a
# `fail` accumulator, numbered sections, `exit "$fail"`.
#
# HONEST LIMIT: this proves the lock's LOGIC — atomicity of the acquire, the
# stale rules, release on every exit path. It does NOT prove that a gate wrapped
# in it uses less CPU, and it cannot reproduce the original incident (a box at
# load 109) in a test. It is a tripwire against the lock quietly becoming a
# no-op, which is the failure mode that would look exactly like success.
self_test() {
  st_fail=0
  # Canonical from the start: section 8 hands the lock dir to the nesting rule
  # as a string, and macOS's TMPDIR sits behind a symlink.
  # Two steps, each failing the run under `set -e`: `cd "$(mktemp …)"` on a
  # failed mktemp is `cd ""`, which succeeds in place, and the EXIT trap below
  # would then delete the caller's cwd.
  st_tmp="$(mktemp -d "${TMPDIR:-/tmp}/fleet-lock-selftest.XXXXXX")"
  st_tmp="$(cd "$st_tmp" && pwd -P)"
  trap 'rm -rf "$st_tmp"' EXIT
  # A self-test run inside some lock must not inherit that lock's marker.
  unset FLEET_LOCK_HELD_DIRS
  st_lock="$st_tmp/lock.d"

  st_ran=0
  st_skipped=0
  pass() { st_ran=$((st_ran + 1)); printf 'PASS  %s\n' "$*"; }
  bad()  { st_ran=$((st_ran + 1)); printf 'FAIL  %s\n' "$*"; st_fail=1; }

  printf 'fleet-lock self-test  (lock root: %s)\n\n' "$st_tmp"

  run_locked() { "$SELF" --lock-dir "$st_lock" "$@"; }
  # Backgrounded holders are launched through `hold` and NOT through
  # `run_locked`: a shell FUNCTION run with `&` makes `$!` the intermediate
  # subshell rather than fleet-lock.sh, so `kill "$!"` would hit the subshell
  # and orphan the wrapper. Section 5 kills by pid and reported a product
  # defect that did not exist until this was pinned down (macOS, 2026-08-19).
  hold() { "$SELF" --lock-dir "$st_lock" "$@" >/dev/null 2>&1 & st_holder=$!; }

  # --- 1. POSITIVE CONTROL: the instrument can see BOTH outcomes ------------
  # A lock that never engages passes the free case; a lock that always refuses
  # passes the held case. Only proving the variable VARIES at this layer shows
  # the mechanism is real. Everything below rests on this section.
  st_rc=0; run_locked --wait 0 --name free -- true >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = 0 ]; then
    pass "1a control (lock free): acquires and runs, exit 0"
  else
    bad "1a control (lock free): expected exit 0, got $st_rc"
  fi

  hold --wait 0 --name holder-1 --eta 1 -- sleep 6
  st_spin=0
  while [ ! -f "$st_lock/pid" ] && [ "$st_spin" -lt 50 ]; do sleep 0.1; st_spin=$((st_spin+1)); done

  if [ -f "$st_lock/pid" ]; then
    pass "1b the lock directory and its pid file exist while a holder runs"
  else
    bad "1b holder never created ${st_lock}/pid — every later assertion is void"
  fi

  st_rc=0; run_locked --wait 0 --name contender -- true >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = "$EX_TEMPFAIL" ]; then
    pass "1c control (lock held): refuses with EX_TEMPFAIL ($EX_TEMPFAIL)"
  else
    bad "1c control (lock held): expected $EX_TEMPFAIL, got $st_rc — the lock is not engaging"
  fi

  # The refusal must come from the LOCK, not from the command being broken:
  # the same command, same instant, same held lock, bypass on -> exit 0.
  st_rc=0; FLEET_LOCK=0 run_locked --wait 0 --name bypass -- true >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = 0 ]; then
    pass "1d the refusal is the lock's doing (FLEET_LOCK=0 runs the same command, exit 0)"
  else
    bad "1d FLEET_LOCK=0 should bypass while held; got $st_rc"
  fi

  # --- 2. serialization: a waiter runs AFTER the holder, never beside it ----
  st_order="$st_tmp/order"
  : > "$st_order"
  st_rc=0
  run_locked --wait 30 --name waiter -- sh -c "echo waiter-start >> '$st_order'" >/dev/null 2>&1 || st_rc=$?
  wait "$st_holder" 2>/dev/null || true
  printf 'holder-end\n' >> "$st_order"
  if [ "$st_rc" = 0 ] && [ "$(head -n 1 "$st_order")" = waiter-start ]; then
    # The waiter blocked for the holder's full 6s, then ran: it appears first
    # in the file only because the holder's end-marker is written after `wait`.
    pass "2 a waiter blocks until the holder finishes, then runs (exit 0)"
  else
    bad "2 waiter did not serialize behind the holder (exit $st_rc)"
  fi
  if [ ! -d "$st_lock" ]; then
    pass "2b the lock is gone once both finished"
  else
    bad "2b lock directory survived both runs: $st_lock"
  fi

  # --- 3. bounded wait: expires, refuses, and names who holds it ------------
  hold --wait 0 --name holder-blurb --eta 2 -- sleep 12
  st_spin=0
  while [ ! -f "$st_lock/pid" ] && [ "$st_spin" -lt 50 ]; do sleep 0.1; st_spin=$((st_spin+1)); done
  st_t0="$(now)"
  st_rc=0
  st_err="$(run_locked --wait 2 --name impatient -- true 2>&1 >/dev/null)" || st_rc=$?
  st_dt="$(( $(now) - st_t0 ))"
  if [ "$st_rc" = "$EX_TEMPFAIL" ] && [ "$st_dt" -le 10 ]; then
    pass "3a the wait is bounded: refused after ${st_dt}s (asked for 2s)"
  else
    bad "3a expected $EX_TEMPFAIL within ~2s; got exit $st_rc after ${st_dt}s"
  fi
  if printf '%s' "$st_err" | grep -q 'holder-blurb'; then
    pass "3b the refusal names the holder"
  else
    bad "3b the refusal did not print the holder blurb"
  fi
  if printf '%s' "$st_err" | grep -qE 'eta: +[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]+Z'; then
    pass "3c the blurb carries an estimated completion time in UTC"
  else
    bad "3c no RFC-3339 UTC eta in the blurb (the date shim may have failed)"
  fi
  kill "$st_holder" 2>/dev/null || true
  wait "$st_holder" 2>/dev/null || true
  rm -rf "$st_lock"

  # --- 4. stale locks are broken, live ones are not ------------------------
  # A reliably-dead pid: spawn, reap, reuse the number.
  ( exit 0 ) & st_dead=$!; wait "$st_dead" 2>/dev/null || true
  mkdir -p "$st_lock"
  printf '%s\n' "$st_dead" > "$st_lock/pid"
  boot_id > "$st_lock/boot"
  printf 'holder:   corpse\n' > "$st_lock/info"
  st_rc=0
  st_err="$(run_locked --wait 0 --name reaper -- true 2>&1 >/dev/null)" || st_rc=$?
  if [ "$st_rc" = 0 ] && printf '%s' "$st_err" | grep -q 'BREAKING'; then
    pass "4a a lock whose holder pid is gone is broken and re-acquired"
  else
    bad "4a stale (dead pid) lock not broken: exit $st_rc"
  fi
  rm -rf "$st_lock"

  mkdir -p "$st_lock"
  printf '%s\n' "$$" > "$st_lock/pid"          # ALIVE pid ...
  printf 'boot-from-a-previous-life\n' > "$st_lock/boot"   # ... but a prior boot
  printf 'holder:   ghost\n' > "$st_lock/info"
  # Sandboxed macOS can deny `sysctl kern.boottime`. Exercise the mismatch
  # rule with a narrow command shim there instead of turning "unknown" into a
  # claim about staleness. Linux reads /proc and never needs the shim.
  st_boot_path="$PATH"
  if [ "$(boot_id)" = unknown ]; then
    st_bin="$st_tmp/bin"
    mkdir -p "$st_bin"
    printf '%s\n' '#!/bin/sh' 'printf "mock-current-boot\n"' > "$st_bin/sysctl"
    chmod +x "$st_bin/sysctl"
    st_boot_path="$st_bin:$PATH"
  fi
  st_rc=0
  st_err="$(PATH="$st_boot_path" run_locked --wait 0 --name reaper -- true 2>&1 >/dev/null)" || st_rc=$?
  if [ "$st_rc" = 0 ] && printf '%s' "$st_err" | grep -q 'previous boot'; then
    pass "4b a lock from before the last reboot is broken (pid reuse cannot impersonate)"
  else
    bad "4b boot-mismatch lock not broken: exit $st_rc"
  fi
  rm -rf "$st_lock"

  # A pid-less lock is a holder mid-acquire, NOT wreckage — until the grace
  # period passes. Both directions, because this is the rule that makes the
  # stale-break race-free.
  mkdir -p "$st_lock"
  st_rc=0; run_locked --wait 1 --name early -- true >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = "$EX_TEMPFAIL" ]; then
    pass "4c a FRESH pid-less lock is respected (a holder between mkdir and write)"
  else
    bad "4c fresh pid-less lock was broken — the stale-break race is open (exit $st_rc)"
  fi
  touch -t 202001010000 "$st_lock"
  st_rc=0
  st_err="$(run_locked --wait 0 --name late -- true 2>&1 >/dev/null)" || st_rc=$?
  if [ "$st_rc" = 0 ] && printf '%s' "$st_err" | grep -q 'no pid file'; then
    pass "4d an OLD pid-less lock is wreckage and is broken"
  else
    bad "4d old pid-less lock not broken: exit $st_rc"
  fi
  rm -rf "$st_lock"

  # --- 5. release happens on every exit path -------------------------------
  st_rc=0; run_locked --wait 0 --name failer -- sh -c 'exit 7' >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = 7 ] && [ ! -d "$st_lock" ]; then
    pass "5a a failing command releases the lock and its exit code passes through (7)"
  else
    bad "5a expected exit 7 and no lock; got $st_rc, lock present: $([ -d "$st_lock" ] && echo yes || echo no)"
  fi

  # The wrapped command reports its own pid and then `exec`s, so the recorded
  # pid IS the long-running process — letting this assert the thing that
  # actually matters: a killed wrapper must not leave the heavy command running
  # against a lock nobody holds any more.
  st_cpid_file="$st_tmp/child.pid"
  # shellcheck disable=SC2016  # $$ and $0 belong to the INNER sh, by design
  hold --wait 0 --name signalled -- \
    sh -c 'echo $$ > "$0"; exec sleep 30' "$st_cpid_file"
  st_spin=0
  while { [ ! -f "$st_lock/pid" ] || [ ! -s "$st_cpid_file" ]; } && [ "$st_spin" -lt 60 ]; do
    sleep 0.1; st_spin=$((st_spin+1))
  done
  st_cpid="$(cat "$st_cpid_file" 2>/dev/null || printf '')"
  kill -TERM "$st_holder" 2>/dev/null || true
  wait "$st_holder" 2>/dev/null || true
  st_spin=0
  while [ -d "$st_lock" ] && [ "$st_spin" -lt 50 ]; do sleep 0.1; st_spin=$((st_spin+1)); done
  if [ ! -d "$st_lock" ]; then
    pass "5b SIGTERM to the wrapper releases the lock"
  else
    bad "5b lock survived SIGTERM — a killed gate would wedge the box for everyone"
  fi
  # 5b and 5c are NOT redundant, and the difference is not obvious. bash runs
  # the EXIT trap even when it dies on an untrapped SIGTERM, so 5b still passes
  # with the INT/TERM/HUP traps spliced out — proven by hand-splicing them
  # (2026-08-19). What those traps uniquely buy is 5c: forwarding the signal to
  # the child. Delete them and the lock is released while the heavy command
  # keeps running — unlocked, on a box that now believes it is free. 5c is the
  # assertion that catches that, so do not "simplify" the two into one.
  st_spin=0
  while pid_alive "$st_cpid" && [ "$st_spin" -lt 50 ]; do sleep 0.1; st_spin=$((st_spin+1)); done
  if [ -n "$st_cpid" ] && ! pid_alive "$st_cpid"; then
    pass "5c the wrapped command dies with the wrapper (pid ${st_cpid} is gone)"
  else
    bad "5c the wrapped command outlived the wrapper (pid ${st_cpid:-<unknown>}) — it would run unlocked"
    kill -9 "$st_cpid" 2>/dev/null || true
  fi

  # SIGKILL cannot be trapped. The child pid in the lock must keep an orphaned
  # heavy command authoritative until it actually exits.
  hold --wait 0 --name sigkill-wrapper -- sleep 4
  st_spin=0
  while { [ ! -s "$st_lock/child_pid" ] || [ ! -f "$st_lock/pid" ]; } && [ "$st_spin" -lt 60 ]; do
    sleep 0.1; st_spin=$((st_spin+1))
  done
  st_orphan="$(cat "$st_lock/child_pid" 2>/dev/null || printf '')"
  kill -9 "$st_holder" 2>/dev/null || true
  wait "$st_holder" 2>/dev/null || true
  st_rc=0; run_locked --wait 0 --name premature -- true >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = "$EX_TEMPFAIL" ] && pid_alive "$st_orphan"; then
    pass "5d SIGKILLed wrapper leaves its live child holding the lock"
  else
    bad "5d orphan child did not retain the lock (exit $st_rc, child ${st_orphan:-<unknown>})"
  fi
  st_spin=0
  while pid_alive "$st_orphan" && [ "$st_spin" -lt 80 ]; do sleep 0.1; st_spin=$((st_spin+1)); done
  st_rc=0; run_locked --wait 0 --name after-orphan -- true >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = 0 ]; then
    pass "5e the lock becomes stale only after the orphan child exits"
  else
    bad "5e lock did not clear after orphan child exit (exit $st_rc)"
    kill -9 "$st_orphan" 2>/dev/null || true
  fi

  # A lock that vanishes under a live holder must release quietly: there is
  # nothing to remove and nothing has gone wrong from this process's side.
  # Without the guard this printed "no longer ours (pid  != N)" with an empty
  # pid, which reads like the corruption it is not.
  rm -rf "$st_lock"
  # shellcheck disable=SC2016  # $0 is the INNER sh's argument, by design
  st_err="$(run_locked --wait 0 --name vanisher -- sh -c 'rm -rf "$0"' "$st_lock" 2>&1 >/dev/null)"
  st_rc=$?
  if [ "$st_rc" = 0 ] && ! printf '%s' "$st_err" | grep -q 'no longer ours'; then
    pass "5f a lock that vanished under its holder releases quietly"
  else
    bad "5f expected a quiet release when the lock is already gone (exit $st_rc): $st_err"
  fi

  # --- 6. bypass leaves no trace -------------------------------------------
  rm -rf "$st_lock"
  st_rc=0; FLEET_LOCK=0 run_locked --wait 0 --name off -- true >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = 0 ] && [ ! -d "$st_lock" ]; then
    pass "6 FLEET_LOCK=0 runs the command and creates no lock at all"
  else
    bad "6 bypass misbehaved: exit $st_rc, lock present: $([ -d "$st_lock" ] && echo yes || echo no)"
  fi

  # --- 7. degraded, never failing ------------------------------------------
  # An unusable lock root must not stop work. This is the one case where the
  # lock gives up its guarantee on purpose, so it must be LOUD.
  st_rc=0
  st_err="$("$SELF" --lock-dir /proc/definitely-not-writable/lock.d --wait 0 \
            --name degraded -- true 2>&1 >/dev/null)" || st_rc=$?
  if [ "$st_rc" = 0 ] && printf '%s' "$st_err" | grep -qi 'unusable\|WARNING'; then
    pass "7 an unusable lock root warns and still runs the command (degraded, not failing)"
  else
    bad "7 expected a warning and exit 0 from an unusable lock root; got $st_rc"
  fi

  # --- 8. nested: run inside an ancestor's lock, never wait on it -----------
  # Every inner acquire gets --wait 2: a nesting rule that stopped working
  # shows up as exit 75 after two seconds, not as an hour-long hang.
  # The inner call sits one shell below the holder's child (the `; exit` stops
  # bash exec'ing it), the depth a pre-push hook under a wrapped push has.
  rm -rf "$st_lock"
  st_out="$st_tmp/nested.out"
  : > "$st_out"
  st_rc=0
  # shellcheck disable=SC2016  # $0..$2 belong to the INNER bash, by design
  run_locked --wait 0 --name outer -- bash -c '
    "$0" --lock-dir "$1" --wait 2 --name inner -- true; rc=$?
    [ -f "$1/pid" ] && echo still-held > "$2"
    exit "$rc"' "$SELF" "$st_lock" "$st_out" >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = 0 ]; then
    pass "8a a nested acquire of the SAME lock runs inside it at once (exit 0)"
  else
    bad "8a nested same-lock acquire did not run inside the holder (exit $st_rc) — a self-deadlock"
  fi
  if [ "$(cat "$st_out")" = still-held ]; then
    pass "8b the nested run leaves the ancestor's lock held"
  else
    bad "8b the ancestor's lock was gone after the nested run — the inner call released it"
  fi

  # A different lock is still a lock: held by a third party, it refuses.
  st_lock2="$st_tmp/other.d"
  "$SELF" --lock-dir "$st_lock2" --wait 0 --name third-party -- sleep 8 >/dev/null 2>&1 &
  st_third=$!
  st_spin=0
  while [ ! -f "$st_lock2/pid" ] && [ "$st_spin" -lt 50 ]; do sleep 0.1; st_spin=$((st_spin+1)); done
  st_rc=0
  # shellcheck disable=SC2016  # $0..$1 belong to the INNER bash, by design
  run_locked --wait 0 --name outer -- bash -c '
    "$0" --lock-dir "$1" --wait 2 --name inner -- true; exit $?' "$SELF" "$st_lock2" \
    >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = "$EX_TEMPFAIL" ]; then
    pass "8c inside one lock, a DIFFERENT held lock still refuses ($EX_TEMPFAIL)"
  else
    bad "8c a different held lock was bypassed from inside another (exit $st_rc)"
  fi

  # A stale marker: the env names the lock, but its holder is a live process
  # that is NOT an ancestor (the third party, on the other lock dir).
  st_rc=0
  FLEET_LOCK_HELD_DIRS="$st_lock2" "$SELF" --lock-dir "$st_lock2" --wait 2 --name stale-marker -- true \
    >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = "$EX_TEMPFAIL" ]; then
    pass "8d an inherited marker whose holder is not an ancestor does not bypass ($EX_TEMPFAIL)"
  else
    bad "8d a stale FLEET_LOCK_HELD_DIRS bypassed a lock held by someone else (exit $st_rc)"
  fi
  kill "$st_third" 2>/dev/null || true
  wait "$st_third" 2>/dev/null || true
  rm -rf "$st_lock2"

  # The other half: a lock whose recorded pid IS an ancestor (this self-test)
  # but whose holder never exported it — the shape of a recycled pid.
  rm -rf "$st_lock"
  mkdir -p "$st_lock"
  printf '%s\n' "$$" > "$st_lock/pid"
  boot_id > "$st_lock/boot"
  printf 'holder:   recycled\n' > "$st_lock/info"
  # A long --wait: refusing at once, not after it, is half of what 8e pins.
  st_t0="$(now)"
  st_rc=0
  # The acquire runs one bash below this self-test, and that bash records
  # itself as the lock's child_pid, as an older wrapper's child would: both
  # recorded pids are ancestors, the child the nearer. The refusal must name
  # the WRAPPER pid, the one the holder blurb prints.
  # shellcheck disable=SC2016  # $0..$1 and $$ belong to the INNER bash, by design
  st_err="$(bash -c 'printf "%s\n" "$$" > "$1/child_pid"
    "$0" --lock-dir "$1" --wait 30 --name unmarked -- true; exit $?' "$SELF" "$st_lock" 2>&1 >/dev/null)" \
    || st_rc=$?
  st_dt="$(( $(now) - st_t0 ))"
  if [ "$st_rc" = "$EX_TEMPFAIL" ]; then
    pass "8e an ancestor pid without the marker does not bypass ($EX_TEMPFAIL)"
  else
    bad "8e an unmarked lock was bypassed on ancestry alone (exit $st_rc)"
  fi
  if [ "$st_dt" -le 5 ] && printf '%s' "$st_err" | grep -q "OWN ancestor (pid $$)"; then
    pass "8g … and it refuses at once (${st_dt}s of a 30s wait), naming the wrapper pid ($$) the blurb prints"
  else
    bad "8g an unmarked ancestor's lock was waited on (${st_dt}s), or the refusal named another pid than $$"
  fi
  rm -rf "$st_lock"

  # Two spellings of one lock (a symlinked parent, as /tmp is on macOS) nest.
  ln -s "$st_tmp" "$st_tmp/alias"
  st_rc=0
  # shellcheck disable=SC2016  # $0..$1 belong to the INNER bash, by design
  "$SELF" --lock-dir "$st_tmp/alias/lock.d" --wait 0 --name outer -- bash -c '
    "$0" --lock-dir "$1" --wait 2 --name inner -- true; exit $?' "$SELF" "$st_lock" \
    >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = 0 ]; then
    pass "8f the same lock spelled through a symlink nests (exit 0)"
  else
    bad "8f the same lock under another spelling self-deadlocked (exit $st_rc)"
  fi
  rm -f "$st_tmp/alias"

  # --- 9. the lock lives exactly as long as the wrapped process group --------
  # Each wrapped command records a GRANDCHILD's pid (the heavy work: nextest,
  # cargo) one shell below the wrapped child. `watch_release` then samples
  # until the grandchild is dead AND the lock is gone, failing the first time
  # it sees the lock gone while the grandchild still runs (owed t9/06), and
  # failing on the deadline when either never happens (a deferred signal, as
  # in owed t9/07, holds both). Its stderr is dropped because the shell prints
  # its "Terminated" notice for the signalled wrapper while it samples.
  st_gc="$st_tmp/grandchild.pid"
  wait_for_file() {
    st_spin=0
    while [ ! -s "$1" ] && [ "$st_spin" -lt 100 ]; do sleep 0.1; st_spin=$((st_spin+1)); done
  }
  watch_release() {
    st_gcpid="$(cat "$st_gc" 2>/dev/null || printf '')"
    st_early=0
    st_spin=0
    while [ "$st_spin" -lt 200 ]; do
      if [ ! -d "$st_lock" ]; then
        pid_alive "$st_gcpid" && st_early=1
        break
      fi
      sleep 0.05; st_spin=$((st_spin+1))
    done
    if [ "$st_early" = 0 ] && [ ! -d "$st_lock" ] && [ -n "$st_gcpid" ] && ! pid_alive "$st_gcpid"; then
      return 0
    fi
    WATCH_WHY="lock $([ -d "$st_lock" ] && echo 'still held' || echo released)$([ "$st_early" = 1 ] && echo ' while the grandchild ran'), grandchild ${st_gcpid:-<unknown>} $(pid_alive "$st_gcpid" && echo alive || echo gone)"
    kill -9 "$st_gcpid" 2>/dev/null || true
    return 1
  }
  # The intermediate bash runs the grandchild in the FOREGROUND, as gate.sh
  # runs nextest. `; true` stops bash exec'ing it.
  # shellcheck disable=SC2016  # $0/$$ belong to the inner shells, by design
  st_gc_cmd='sh -c "echo \$\$ > \"\$0\"; exec sleep 30" "$0"; true'

  rm -rf "$st_lock" "$st_gc"
  hold --wait 0 --name t906 -- bash -c "$st_gc_cmd" "$st_gc"
  wait_for_file "$st_gc"
  kill -TERM "$st_holder" 2>/dev/null || true
  if watch_release 2>/dev/null; then
    pass "9a SIGTERM to the wrapper: the grandchild is dead before the lock is released"
  else
    bad "9a SIGTERM to the wrapper: ${WATCH_WHY}"
  fi
  wait "$st_holder" 2>/dev/null || true

  # remote-gate's promote script traps HUP, so its bash defers the signal
  # while its foreground command runs: a HUP to that bash alone stops nothing.
  rm -rf "$st_lock" "$st_gc"
  hold --wait 0 --name t907 -- bash -c "trap 'exit 130' INT TERM HUP; $st_gc_cmd" "$st_gc"
  wait_for_file "$st_gc"
  kill -HUP "$st_holder" 2>/dev/null || true
  if watch_release 2>/dev/null; then
    pass "9b SIGHUP to the wrapper (the box's side of a closed ssh) stops a trapping, deferring child's work and releases"
  else
    bad "9b SIGHUP to the wrapper: ${WATCH_WHY}"
  fi
  wait "$st_holder" 2>/dev/null || true

  # Ctrl-C: the terminal sends SIGINT to its foreground process GROUP. The
  # wrapper is started in a group of its own here (`set -m`) so the self-test
  # can play the terminal, and so it does not start with SIGINT ignored itself.
  rm -rf "$st_lock" "$st_gc"
  set -m
  "$SELF" --lock-dir "$st_lock" --wait 0 --name ctrl-c -- bash -c "$st_gc_cmd" "$st_gc" >/dev/null 2>&1 &
  st_holder=$!
  set +m
  wait_for_file "$st_gc"
  kill -INT -- "-$st_holder" 2>/dev/null || true
  if watch_release 2>/dev/null; then
    pass "9c Ctrl-C (SIGINT to the wrapper's terminal group) stops the wrapped work and releases"
  else
    bad "9c Ctrl-C: ${WATCH_WHY} — the wrapped tree ignores SIGINT, or the wrapper did not forward it"
  fi
  wait "$st_holder" 2>/dev/null || true

  # A SIGKILLed wrapper: its child exits, but the work it started lives on in
  # the child's group; the lock is not stale until the group is empty.
  rm -rf "$st_lock" "$st_gc"
  # shellcheck disable=SC2016  # $0/$! belong to the inner sh, by design
  hold --wait 0 --name sigkill-group -- sh -c 'sleep 4 & echo $! > "$0"; sleep 1' "$st_gc"
  wait_for_file "$st_gc"
  st_gcpid="$(cat "$st_gc" 2>/dev/null || printf '')"
  kill -9 "$st_holder" 2>/dev/null || true
  wait "$st_holder" 2>/dev/null || true
  st_child="$(cat "$st_lock/child_pid" 2>/dev/null || printf '')"
  st_spin=0
  while pid_alive "$st_child" && [ "$st_spin" -lt 40 ]; do sleep 0.1; st_spin=$((st_spin+1)); done
  st_rc=0; run_locked --wait 0 --name premature -- true >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = "$EX_TEMPFAIL" ] && pid_alive "$st_gcpid"; then
    pass "9d a SIGKILLed wrapper whose child exited leaves the group's live work holding the lock"
  else
    bad "9d the lock was judged stale with the group's work still running (exit $st_rc, grandchild ${st_gcpid:-<unknown>})"
  fi
  st_spin=0
  while pid_alive "$st_gcpid" && [ "$st_spin" -lt 80 ]; do sleep 0.1; st_spin=$((st_spin+1)); done
  st_rc=0; run_locked --wait 0 --name after-group -- true >/dev/null 2>&1 || st_rc=$?
  if [ "$st_rc" = 0 ]; then
    pass "9e … and becomes stale once the group is empty"
  else
    bad "9e the lock did not clear after the group emptied (exit $st_rc)"
    kill -9 "$st_gcpid" 2>/dev/null || true
  fi

  # A normal exit: work the command left running in its group (a `gate.sh avf
  # &` inside it) keeps the lock until it ends.
  rm -rf "$st_lock" "$st_gc"
  st_rc=0
  # shellcheck disable=SC2016  # $0/$! belong to the inner sh, by design
  run_locked --wait 0 --name leaves-work -- sh -c 'sleep 2 & echo $! > "$0"' "$st_gc" >/dev/null 2>&1 || st_rc=$?
  st_gcpid="$(cat "$st_gc" 2>/dev/null || printf '')"
  if [ "$st_rc" = 0 ] && [ -n "$st_gcpid" ] && ! pid_alive "$st_gcpid" && [ ! -d "$st_lock" ]; then
    pass "9f a command's leftover background work holds the lock until it ends, then the lock goes"
  else
    bad "9f the wrapper released with the command's background work still running (exit $st_rc, pid ${st_gcpid:-<unknown>} $(pid_alive "$st_gcpid" && echo alive || echo gone))"
    kill -9 "$st_gcpid" 2>/dev/null || true
  fi

  # A group stopped by SIGTTIN (a member opened the terminal to read): the
  # signal stays pending, and a member that traps it never runs its trap, so
  # the wrapper's wait would never end. SIGSTOP plays the terminal here.
  rm -rf "$st_lock" "$st_gc"
  hold --wait 0 --name stopped -- bash -c "trap 'exit 130' INT TERM HUP; $st_gc_cmd" "$st_gc"
  wait_for_file "$st_gc"
  st_child="$(cat "$st_lock/child_pid" 2>/dev/null || printf '')"
  kill -STOP -- "-$st_child" 2>/dev/null || true
  kill -TERM "$st_holder" 2>/dev/null || true
  if watch_release 2>/dev/null; then
    pass "9g SIGTERM to the wrapper of a STOPPED group (a trapping member included) still stops it and releases"
  else
    bad "9g a stopped group: ${WATCH_WHY} — the wrapper waits on a group nothing resumes"
    kill -CONT -- "-$st_child" 2>/dev/null || true
  fi
  wait "$st_holder" 2>/dev/null || true

  # The signal path with a dead stderr (a hung-up terminal gives EIO; a closed
  # descriptor fails the same way): a failed message must not end the wrapper
  # before the group is empty. The grandchild ignores TERM and outlives the
  # child by 3 s, so the wrapper must say it is waiting, and fail to.
  rm -rf "$st_lock" "$st_gc"
  # shellcheck disable=SC2016  # $0/$$ belong to the inner shells, by design
  "$SELF" --lock-dir "$st_lock" --wait 0 --name dead-stderr -- \
    bash -c 'sh -c "trap \"\" TERM; echo \$\$ > \"\$0\"; exec sleep 3" "$0"; true' "$st_gc" >/dev/null 2>&- &
  st_holder=$!
  wait_for_file "$st_gc"
  kill -TERM "$st_holder" 2>/dev/null || true
  if watch_release 2>/dev/null; then
    pass "9h with stderr gone, the signal path still holds the lock until the group is empty"
  else
    bad "9h with stderr gone: ${WATCH_WHY}"
  fi
  wait "$st_holder" 2>/dev/null || true

  # The same on a normal exit, where errexit is still on: 9f with stderr gone.
  rm -rf "$st_lock" "$st_gc"
  st_rc=0
  # shellcheck disable=SC2016  # $0/$! belong to the inner sh, by design
  run_locked --wait 0 --name leaves-work-quietly -- sh -c 'sleep 2 & echo $! > "$0"' "$st_gc" >/dev/null 2>&- || st_rc=$?
  st_gcpid="$(cat "$st_gc" 2>/dev/null || printf '')"
  if [ "$st_rc" = 0 ] && [ -n "$st_gcpid" ] && ! pid_alive "$st_gcpid" && [ ! -d "$st_lock" ]; then
    pass "9i with stderr gone, a normal exit still holds the lock until the leftover work ends"
  else
    bad "9i with stderr gone, a normal exit released early or failed (exit $st_rc, pid ${st_gcpid:-<unknown>} $(pid_alive "$st_gcpid" && echo alive || echo gone))"
    kill -9 "$st_gcpid" 2>/dev/null || true
  fi
  rm -rf "$st_lock" "$st_gc"

  # A zombie is not a member. perl stands in for a parent that never reaps
  # (a container's pid 1): its child leads its own group and exits.
  if command -v perl >/dev/null 2>&1; then
    st_zfile="$st_tmp/zombie.pid"
    perl -e 'my $p = fork; if (!$p) { setpgrp(0, 0); exit 0 } open my $f, ">", $ARGV[0]; print $f "$p\n"; close $f; sleep 6' "$st_zfile" &
    st_zparent=$!
    wait_for_file "$st_zfile"
    st_zpid="$(cat "$st_zfile" 2>/dev/null || printf '')"
    st_spin=0
    while [ "$(ps -o stat= -p "$st_zpid" 2>/dev/null | cut -c1)" != Z ] && [ "$st_spin" -lt 50 ]; do sleep 0.1; st_spin=$((st_spin+1)); done
    if [ "$(ps -o stat= -p "$st_zpid" 2>/dev/null | cut -c1)" = Z ] && ! group_alive "$st_zpid"; then
      pass "9j a process group holding only a zombie counts as empty"
    else
      bad "9j a zombie-only group ${st_zpid:-<unknown>} counted as alive (or no zombie formed: $(ps -o stat= -p "$st_zpid" 2>/dev/null))"
    fi
    kill "$st_zparent" 2>/dev/null || true
    wait "$st_zparent" 2>/dev/null || true
  else
    st_skipped=$((st_skipped + 1))
    printf 'SKIP  9j no perl to stand in for a non-reaping parent\n'
  fi

  # A pid file gone under the holder (a broken-and-retaken lock between its
  # mkdir and its pid write): release says it is not ours, without a raw shell
  # error about the missing file.
  rm -rf "$st_lock"
  # shellcheck disable=SC2016  # $0 belongs to the inner sh, by design
  st_err="$(run_locked --wait 0 --name pidless -- sh -c 'rm -f "$0/pid"' "$st_lock" 2>&1 >/dev/null)" || true
  if printf '%s' "$st_err" | grep -q 'no longer ours' && ! printf '%s' "$st_err" | grep -q 'No such file'; then
    pass "9k a release whose pid file is gone says it is not ours, with no raw shell error about the file"
  else
    bad "9k the release did not say it was not ours, or printed a raw shell error: $st_err"
  fi
  rm -rf "$st_lock"

  # --- 10. --help prints the whole header ----------------------------------
  st_help="$("$SELF" --help 2>&1)" || true
  if printf '%s' "$st_help" | grep -q 'exit 75' && printf '%s' "$st_help" | grep -q 'FLEET_LOCK_HELD_DIRS is set BY'; then
    pass "10 --help prints the header through its last line (exit 75, nesting, env knobs)"
  else
    bad "10 --help cut the header short"
  fi

  printf '\n'
  # The count is DERIVED, never a literal: a check that silently stops running
  # would otherwise leave the summary line reading exactly as before.
  if [ "$st_fail" = 0 ]; then
    # A skipped check is named in the summary, never silently subtracted.
    printf 'fleet-lock self-test: all %s checks passed%s.\n' "$st_ran" \
      "$([ "$st_skipped" = 0 ] || printf ' (%s skipped: see SKIP above)' "$st_skipped")"
  else
    printf 'fleet-lock self-test: FAILURES above (%s checks ran).\n' "$st_ran"
  fi
  exit "$st_fail"
}

# --- argument parsing -------------------------------------------------------
while [ $# -gt 0 ]; do
  case "$1" in
    --wait)      WAIT_SECS="${2:?--wait needs seconds}"; shift 2 ;;
    --eta)       ETA_MINS="${2:?--eta needs minutes}"; shift 2 ;;
    --name)      LOCK_NAME="${2:?--name needs a value}"; shift 2 ;;
    --lock-dir)  LOCK_DIR="${2:?--lock-dir needs a path}"; shift 2 ;;
    --self-test) self_test ;;
    -h|--help)   usage 0 ;;
    --)          shift; break ;;
    -*)          say "unknown option: $1"; usage 2 ;;
    *)           break ;;
  esac
done

[ $# -gt 0 ] || { say "no command given"; usage 2; }

case "$WAIT_SECS" in (*[!0-9]*) say "--wait must be a whole number of seconds"; exit 2 ;; esac
case "$ETA_MINS"  in (*[!0-9]*) say "--eta must be a whole number of minutes"; exit 2 ;; esac

CMD_DESC="$*"
[ -n "$LOCK_NAME" ] || LOCK_NAME="$1"
START_EPOCH="$(now)"

# --- bypass -----------------------------------------------------------------
# The escape hatch, for when the operator knows the box is theirs. Deliberately
# an env var and not a flag: it belongs to the person driving the box, not to
# the script that happens to be running.
if [ "${FLEET_LOCK:-1}" = 0 ]; then
  exec "$@"
fi

LOCK_DIR="$(canon_dir "$LOCK_DIR")"

# --- nested -----------------------------------------------------------------
# Already inside this lock (header): run in it. `exec`, and no trap, so this
# process can never release the ancestor's lock.
#
# An ancestor holding it WITHOUT the marker is refused at once. That ancestor
# is normally waiting on this very process (a push waits for its hook), so a
# wait would be on itself and could only time out: a full --wait (default an
# hour) for nothing. Two things look like this: a wrapper from an older
# fleet-lock.sh, and a dead holder whose pid an ancestor now reuses. The
# second is never judged stale while that ancestor lives (a live pid never
# is), here or in the acquire path, so it needs a person.
# A provably stale lock (taken before the last reboot) is not an ancestor's
# whatever its recycled pid says: it takes the acquire path and is broken.
if held_by_ancestor && ! is_stale; then
  if marker_names_lock; then
    say "${LOCK_DIR} is already held by this process's ancestor (pid ${NEST_HOLDER}); running inside that lock."
    exec "$@"
  fi
  say "${LOCK_DIR} is held by this process's OWN ancestor (pid ${NEST_HOLDER}), which did not mark it as"
  say "held for its children. Waiting would be waiting on itself, so this refuses now."
  say "  - Most often the wrapper is an older fleet-lock.sh: wrap with this checkout's"
  say "    tools/fleet/fleet-lock.sh, or do not wrap."
  say "  - If no wrapper of yours took this lock (compare the holder and started lines below with your"
  say "    own), its holder died and an ancestor of yours reuses its pid: the lock is abandoned, and"
  say "    nothing will break it while that ancestor lives. Remove ${LOCK_DIR}."
  show_holder
  exit "$EX_TEMPFAIL"
fi

# --- run --------------------------------------------------------------------
set +e
acquire
ACQ=$?
set -e

case "$ACQ" in
  0) ;;
  1) if [ "$WAIT_SECS" -le 0 ]; then
       say "the box is busy and --wait is 0 — refusing rather than piling on."
     else
       say "TIMED OUT after ${WAIT_SECS}s — the box is still busy, so this refuses rather than piling on."
     fi
     show_holder
     show_holder_check
     say "wait and retry, or override with FLEET_LOCK=0 if you know the box is yours."
     exit "$EX_TEMPFAIL" ;;
  *) warn "proceeding WITHOUT a lock — concurrent heavy work on this box is now possible."
     exec "$@" ;;
esac

trap 'release' EXIT

# The lock's lifetime is the wrapped command's PROCESS GROUP, not its direct
# child. Signalling only the child released the lock while its descendants ran
# on (owed t9/06), and when that child was a bash with a foreground command of
# its own (remote-gate's promote script running gate.sh) it deferred the signal
# until that command ended, so a cancelled remote gate kept the box's lock and
# its cargo under pid 1 (owed t9/07, traced on odin 2026-10-21).
# Stop the group; then hold the lock until nothing in it is left.
wait_for_group() {
  group_alive "$CHILD" || return 0
  say "waiting for the rest of process group ${CHILD} to exit before releasing ${LOCK_DIR}"
  while group_alive "$CHILD"; do sleep 1; done
}
# shellcheck disable=SC2329  # invoked from the traps installed just below
on_signal() {
  # Nothing on this path may end the script before `release` but the release.
  set +e
  # A hangup means the terminal is gone: every write to it fails with EIO.
  [ "$1" != HUP ] || exec >/dev/null 2>&1
  # Caught between the fork and `CHILD=$!`: replay it once the pid is known,
  # rather than release with the child already started.
  if [ -z "$CHILD" ]; then PENDING_SIGNAL="$1"; set -e; return 0; fi
  # The group only, never the bare pid (once reaped, CHILD names a reusable
  # pid), and only while the group lives: an empty group's number is reusable
  # too, which is also why the main path drops these traps once it is empty.
  # CONT after the signal, as a shell does for a stopped job: a member stopped
  # by SIGTTIN or SIGTTOU (it opened the terminal to prompt) would hold the
  # signal pending, and a member that traps it would never run the trap.
  if group_alive "$CHILD"; then
    kill -"$1" -- "-$CHILD" 2>/dev/null
    kill -CONT -- "-$CHILD" 2>/dev/null
  fi
  wait "$CHILD" 2>/dev/null
  wait_for_group
  release
  trap - "$1"
  kill -"$1" $$
}
# Set here, never inherited: a CHILD or PENDING_SIGNAL from the environment
# would aim on_signal at another process group, or replay a signal never sent.
CHILD=''
PENDING_SIGNAL=''
trap 'on_signal INT'  INT
trap 'on_signal TERM' TERM
trap 'on_signal HUP'  HUP

# Backgrounded and waited on, NOT exec'd and NOT run in the foreground: `exec`
# would replace this process and lose the release, and a foreground child makes
# bash defer signal handling until it exits, so `kill -TERM` on the wrapper
# would leave the lock held while the command ran on.
# `set -m` for the launch only, for two things measured on macOS bash 3.2 and
# Linux bash 5.3: the child leads its OWN process group (pgid = its pid), which
# is what on_signal and the stale check address; and it no longer starts with
# SIGINT and SIGQUIT ignored, which bash does to a background command when job
# control is off, so Ctrl-C reached the wrapped tree and nothing in it died.
# The cost: the child is not the terminal's foreground group, so a terminal
# Ctrl-C reaches this wrapper, which forwards it to the group; output to the
# pty is unaffected (`tostop` is off and isatty / the window size still read),
# but a wrapped command that opens the terminal to prompt (a passphrase; stdin
# stays /dev/null, as before) stops: SIGTTIN on a read, SIGTTOU on the
# tcsetattr a prompt makes even with `tostop` off (measured on macOS), and the
# run waits until a signal (owed t9/09). Setting `-m`
# neither moves this process into a new group nor takes the terminal.
# A fresh bash (rather than a `( ... )` subshell) makes `$$` the child pid even
# on macOS's Bash 3.2, which has no BASHPID. It publishes before exec. If the
# wrapper is SIGKILLed in the fork/publication window, the child still records
# itself; child_pending protects the window until publication or grace expiry.
# The child (and everything under it) learns which locks it runs inside.
# `</dev/null` keeps the stdin the child always had: bash gives a background
# command /dev/null when job control is off, and would not with `-m` on.
set -m
# shellcheck disable=SC2016  # the -c body's $1/$@ belong to the child bash
FLEET_LOCK_HELD_DIRS="${FLEET_LOCK_HELD_DIRS:+$FLEET_LOCK_HELD_DIRS:}$LOCK_DIR" "${BASH:-bash}" -c '
  lock_dir=$1
  shift
  printf "%s\n" "$$" > "$lock_dir/child_pid.tmp"
  mv "$lock_dir/child_pid.tmp" "$lock_dir/child_pid"
  rm -f "$lock_dir/child_pending"
  exec "$@"
' fleet-lock-child "$LOCK_DIR" "$@" </dev/null &
CHILD=$!
set +m
[ -z "$PENDING_SIGNAL" ] || on_signal "$PENDING_SIGNAL"
STATUS=0
wait "$CHILD" || STATUS=$?
# A normal exit too: anything the command left running in its group (a
# `gate.sh avf &` inside it) still holds the box.
wait_for_group
# The group is empty, and its number reusable: a signal from here on takes the
# default action, and the EXIT trap releases (finishing a release it cut short).
trap - INT TERM HUP
release
exit "$STATUS"
