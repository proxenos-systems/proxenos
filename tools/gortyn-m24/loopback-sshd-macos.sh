#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/2.4 P2-16 — flip a macOS seat's sshd to loopback-only, reversibly.
#
# The macOS twin of loopback-sshd-linux.sh. The mechanism is different, and
# the difference is the whole point: on macOS `sshd` is started by launchd
# from an inetd-style listening socket that LAUNCHD owns, so `ListenAddress`
# in /etc/ssh/sshd_config binds nothing — Remote Login is on the wildcard
# address or it is off. The flip therefore REPLACES the system service:
# Remote Login off, and a daemon-mode sshd of our own bound to loopback.
#
#   loopback-sshd-macos.sh arm      # Remote Login off + our loopback daemon
#   loopback-sshd-macos.sh verify   # loopback-only? then mark + cancel the dead-man
#   loopback-sshd-macos.sh revert   # our daemon out, Remote Login back as it was
#   loopback-sshd-macos.sh deadman  # a detached revert timer AND a boot-time revert
#   loopback-sshd-macos.sh cancel   # cancel both (what `verify` does on success)
#   loopback-sshd-macos.sh status   # what is installed, what is listening
#   loopback-sshd-macos.sh --self-test   # hermetic; touches no box
#
# Options: [--port N] [--deadman-minutes N] [--prefix DIR] [--dry-run]
#          [--listen-cmd CMD] [--remote-login-cmd CMD]
#
# `netstat`, NOT `lsof`: an unprivileged `lsof -iTCP:22 -sTCP:LISTEN` cannot
# see the listener launchd holds for sshd — during the M2.3 collection fulla
# answered `open` from off the box while lsof printed nothing.
#
# arm RECORDS whether Remote Login was on, because revert has to put the box
# back the way it was: thor never ran sshd, fulla did. A revert that guesses
# either strands a seat or re-opens one that was always closed.
#
# THE DEAD-MAN. `arm` without `deadman` first is how a seat is stranded, and
# `bootout` of the system sshd kills IN-FLIGHT sessions — LAN and mesh alike
# — so on this platform the flip is one detached run with the dead-man
# already armed. Escalation is Screen Sharing, then the box's keyboard.
#
# NEVER EDIT A RUNNING SCRIPT: bash reads its input by byte offset, so an
# in-flight edit corrupts the run. This script copies itself into $TMPDIR and
# re-executes from there before it touches anything.
#
# The GATE is not this script — it is `tools/fleet/scan-ssh-exposure.sh
# --expect-loopback` from OFF the box. `verify` is the local half.
set -euo pipefail

orig_args=("$@")
verb=""
port=22
deadman_minutes=15
prefix=""
dry_run=0
self_test=0
listen_cmd=""
remote_login_cmd=""

usage() {
  sed -n '5,32p' "$0" >&2
  exit 2
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    arm|verify|revert|deadman|cancel|status)
      [[ -z "$verb" ]] || { echo "error: two verbs given ($verb, $1)" >&2; exit 2; }
      verb="$1"; shift ;;
    --port) port="${2:?}"; shift 2 ;;
    --deadman-minutes) deadman_minutes="${2:?}"; shift 2 ;;
    --prefix) prefix="${2:?}"; shift 2 ;;
    --dry-run) dry_run=1; shift ;;
    --listen-cmd) listen_cmd="${2:?}"; shift 2 ;;
    --remote-login-cmd) remote_login_cmd="${2:?}"; shift 2 ;;
    --self-test) self_test=1; shift ;;
    -h|--help) usage ;;
    *) echo "error: unknown argument: $1" >&2; usage ;;
  esac
done

# `$port` is interpolated into a launchd plist argument vector: a number.
if ! [[ "$port" =~ ^[0-9]{1,5}$ ]] || ((10#$port < 1 || 10#$port > 65535)); then
  echo "error: --port must be an integer in 1..65535, got '$port'" >&2
  exit 2
fi
port=$((10#$port))
if ! [[ "$deadman_minutes" =~ ^[0-9]{1,4}$ ]] || ((10#$deadman_minutes < 1)); then
  echo "error: --deadman-minutes must be a positive integer, got '$deadman_minutes'" >&2
  exit 2
fi
deadman_minutes=$((10#$deadman_minutes))

# ---- self-copy: never run from a file that may be edited under us ----
if [[ "$self_test" == 0 && "$dry_run" == 0 && -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]]; then
  copy="$(mktemp "${TMPDIR:-/tmp}/proxenos-loopback-sshd.XXXXXX")"
  cat "$0" >"$copy"
  chmod 0700 "$copy"
  PROXENOS_LOOPBACK_SELF_COPY="$copy" exec "$copy" "${orig_args[@]}"
fi
# shellcheck disable=SC2064  # the path is fixed at trap time, deliberately
[[ -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]] || trap "rm -f '${PROXENOS_LOOPBACK_SELF_COPY}'" EXIT
# The trap is safe ONLY because the dead-man does not reference this copy:
# `deadman` installs its own DURABLE copy and registers both paths against
# that. $TMPDIR is periodically swept and does not survive a reboot, so a
# dead-man pointing there is a dead-man that silently does nothing.

p() { printf '%s%s\n' "$prefix" "$1"; }
LABEL="systems.proxenos.sshd-loopback"
DEADMAN_LABEL="systems.proxenos.sshd-loopback-deadman"
PLIST="$(p "/Library/LaunchDaemons/${LABEL}.plist")"
DEADMAN_PLIST="$(p "/Library/LaunchDaemons/${DEADMAN_LABEL}.plist")"
STATE_DIR="$(p /var/db/proxenos-loopback-sshd)"
STATE="$STATE_DIR/state.env"
MARKER="$STATE_DIR/.loopback-verified"
DEADMAN_PID="$STATE_DIR/deadman.pid"
# Where the dead-man's two paths find this script: a real filesystem, not
# the swept temp dir the self-copy lives on. `cancel` removes it.
DURABLE="$(p /usr/local/sbin/proxenos-loopback-sshd)"

run() {
  if [[ "$dry_run" == 1 ]]; then printf 'WOULD RUN: %s\n' "$*"; return 0; fi
  "$@"
}
# Best-effort teardown: a launchd job that was never bootstrapped, or a
# dead-man process that already exited, fails — and under `set -euo pipefail`
# that aborted `revert` after the plist was removed and `verify` after the
# marker was written. Cancelling something that is not there is success.
run_ok() { run "$@" || true; }
# A bare `--dry-run` is a TRUE preview: it writes nothing. Under `--prefix`
# (a rerouted throwaway root, which is what the self-test uses) the writes do
# happen, so the fixture can be asserted. Without this split, `--dry-run arm`
# planted a live RunAtLoad LaunchDaemon that launchd would bootstrap at the
# next boot, while printing "WOULD RUN" and telling the operator nothing had
# changed — and `--dry-run verify` wrote the marker for real, permanently
# disarming an armed dead-man's gate.
previewing() { [[ "$dry_run" == 1 && -z "$prefix" ]]; }
write_file() {
  local path="$1" content="$2"
  if previewing; then printf 'WOULD WRITE: %s\n' "$path"; return 0; fi
  mkdir -p "$(dirname "$path")"
  printf '%s' "$content" >"$path"
  printf 'WROTE %s\n' "$path"
}
remove_file() {
  if previewing; then printf 'WOULD REMOVE: %s\n' "$1"; return 0; fi
  [[ -e "$1" ]] || return 0
  rm -f "$1"
  printf 'REMOVED %s\n' "$1"
}

# `Remote Login: On` | `Remote Login: Off` — the seam answers in self-test.
remote_login_state() {
  if [[ -n "$remote_login_cmd" ]]; then bash -c "$remote_login_cmd"; return; fi
  systemsetup -getremotelogin 2>/dev/null || echo "Remote Login: Unknown"
}

listen_rows() {
  if [[ -n "$listen_cmd" ]]; then bash -c "$listen_cmd" -- "$port"; return; fi
  netstat -an -p tcp
}
# Classified BY ADDRESS, from the port's LISTEN rows only. The port hangs off
# a DOT in netstat's output, so `::1.22` and `*.22` are the real spellings.
# tools/fleet/scan-ssh-exposure.sh holds the same rule and stays the authority.
classify() {
  awk -v p="$port" '
    BEGIN { rank["loopback"]=1; rank["lan"]=2; rank["wildcard"]=3; worst="" }
    function note(cls) { if (rank[cls] > rank[worst]) worst = cls }
    $NF == "LISTEN" && $4 ~ ("[.]" p "$") {
      addr = $4; sub(/\.[0-9]+$/, "", addr)
      sub(/^\[/, "", addr); sub(/\]$/, "", addr)
      if (addr == "::1" || addr ~ /^127\./ || addr ~ /^::ffff:127\./) note("loopback")
      else if (addr == "0.0.0.0" || addr == "::" || addr == "*") note("wildcard")
      else note("lan") }
    END { print (worst == "" ? "none" : worst) }
  '
}

loopback_plist() {
  cat <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>${LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/sbin/sshd</string>
    <string>-D</string>
    <string>-e</string>
    <string>-f</string><string>/etc/ssh/sshd_config</string>
    <string>-o</string><string>ListenAddress=127.0.0.1</string>
    <string>-o</string><string>ListenAddress=::1</string>
    <string>-p</string><string>${port}</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardErrorPath</key><string>/var/log/proxenos-sshd-loopback.log</string>
</dict>
</plist>
PLIST
}

deadman_plist() {
  local self="$1"
  cat <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>${DEADMAN_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/sh</string>
    <string>-c</string>
    <string>[ -e '${MARKER}' ] || '${self}' revert</string>
  </array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
PLIST
}

do_arm() {
  local state; state="$(remote_login_state)"
  local was="off"
  case "$state" in *On*) was="on" ;; *Off*) was="off" ;; *) was="unknown" ;; esac
  if [[ "$was" == "unknown" ]]; then
    echo "error: could not read Remote Login state ('$state') — revert could not put the box back" >&2
    return 1
  fi
  write_file "$STATE" "remote_login_was=$was
port=$port
armed=$(date -u +%FT%TZ)
"
  # Host keys first: a box that never ran sshd has none, and every dialer
  # then refuses pre-splice on an empty .pub set.
  run ssh-keygen -A
  if [[ "$was" == "on" ]]; then
    # This kills in-flight sessions, LAN and mesh alike — hence the detached
    # single run with the dead-man already armed.
    run launchctl bootout system/com.openssh.sshd
    run launchctl disable system/com.openssh.sshd
  fi
  write_file "$PLIST" "$(loopback_plist)"
  run launchctl bootstrap system "$PLIST"
  printf 'ARMED (Remote Login was %s); now run: verify\n' "$was"
}

do_revert() {
  local was="off"
  [[ ! -e "$STATE" ]] || was="$(awk -F= '$1 == "remote_login_was" { print $2 }' "$STATE")"
  run_ok launchctl bootout "system/$LABEL"
  remove_file "$PLIST"
  if [[ "$was" == "on" ]]; then
    # Best effort: `bootstrap` of an sshd that is already loaded — Remote
    # Login re-enabled out of band while the box was flipped — fails
    # EALREADY, and aborting there left the dead-man armed and its durable
    # copy in place, to re-run and re-fail at every boot.
    run_ok launchctl enable system/com.openssh.sshd
    run_ok launchctl bootstrap system /System/Library/LaunchDaemons/ssh.plist
  fi
  remove_file "$MARKER"
  remove_file "$STATE"
  do_cancel
  printf 'REVERTED (Remote Login back to %s)\n' "$was"
}

do_verify() {
  local class
  class="$(listen_rows | classify)"
  printf 'on-node class: %s\n' "$class"
  if [[ "$class" != "loopback" ]]; then
    printf 'NOT loopback-only — leaving the dead-man armed. Fix or revert.\n' >&2
    return 1
  fi
  write_file "$MARKER" "verified $(date -u +%FT%TZ) port=$port
"
  do_cancel
  printf 'VERIFIED loopback-only; the dead-man is cancelled.\n'
  printf 'The GATE is off-box: tools/fleet/scan-ssh-exposure.sh --expect-loopback\n'
}

do_deadman() {
  # Install the durable copy FIRST: both paths below execute it, and the
  # temp copy this process runs from is deleted when it exits.
  local self="$DURABLE"
  if previewing; then
    printf 'WOULD WRITE: %s\n' "$DURABLE"
  else
    mkdir -p "$(dirname "$DURABLE")" "$STATE_DIR"
    cat "${PROXENOS_LOOPBACK_SELF_COPY:-$0}" >"$DURABLE"
    chmod 0700 "$DURABLE"
    printf 'WROTE %s\n' "$DURABLE"
  fi
  # Path one: a detached timer, for a lost session. Path two: a boot-time
  # LaunchDaemon, for a reboot while flipped (which cancels path one). Both
  # gated on the verified marker.
  if [[ "$dry_run" == 1 ]]; then
    printf "WOULD RUN: nohup sh -c \"sleep %s; [ -e '%s' ] || '%s' revert\" &\n" \
      "$((deadman_minutes * 60))" "$MARKER" "$self"
  else
    nohup sh -c "sleep $((deadman_minutes * 60)); [ -e '$MARKER' ] || '$self' revert" \
      >/dev/null 2>&1 &
    printf '%s\n' "$!" >"$DEADMAN_PID"
    printf 'WROTE %s\n' "$DEADMAN_PID"
  fi
  write_file "$DEADMAN_PLIST" "$(deadman_plist "$self")"
  run launchctl bootstrap system "$DEADMAN_PLIST"
  printf 'DEAD-MAN armed: revert in %s min unless verified, and again at boot.\n' "$deadman_minutes"
  printf 'Both paths execute %s (installed above); `cancel` removes it.\n' "$self"
}

do_cancel() {
  if [[ -e "$DEADMAN_PID" ]]; then
    run_ok kill "$(cat "$DEADMAN_PID")"
    remove_file "$DEADMAN_PID"
  fi
  if [[ -e "$DEADMAN_PLIST" ]]; then
    run_ok launchctl bootout "system/$DEADMAN_LABEL"
    remove_file "$DEADMAN_PLIST"
  fi
  remove_file "$DURABLE"
  printf 'dead-man cancelled\n'
}

do_status() {
  printf 'remote login:  %s\n' "$(remote_login_state)"
  printf 'loopback plist: %s\n' "$([[ -e "$PLIST" ]] && echo present || echo absent)"
  printf 'verified:      %s\n' "$([[ -e "$MARKER" ]] && echo yes || echo no)"
  printf 'boot dead-man: %s\n' "$([[ -e "$DEADMAN_PLIST" ]] && echo armed || echo absent)"
  printf 'on-node class: %s\n' "$(listen_rows | classify)"
}

# ---- self-test: every verb dry-run under a temp prefix; no box is touched ----
if [[ "$self_test" == 1 ]]; then
  fail=0
  checks=0
  skipped=0
  chk() {
    checks=$((checks + 1))
    if [[ "$2" == "$3" ]]; then printf 'PASS  %s\n' "$1"
    else printf 'FAIL  %s: got %q, want %q\n' "$1" "$2" "$3" >&2; fail=1; fi
  }
  stage="$(mktemp -d "${TMPDIR:-/tmp}/loopback-macos-self-test.XXXXXX")"
  # bash 3.2 (macOS) reports a `set -u` abort as exit 0 once an EXIT trap
  # has run, so an aborted self-test would read as passed; the summary
  # line is the sentinel and its absence is exit 70 on every bash.
  self_test_done=0
  self_test_exit() {
    rm -rf "$stage"
    if [[ $self_test_done != 1 ]]; then
      printf 'loopback-sshd-macos self-test ABORTED before its summary\n' >&2
      exit 70
    fi
  }
  trap self_test_exit EXIT
  base=("$0" --prefix "$stage" --dry-run)
  on='echo "Remote Login: On"'
  off='echo "Remote Login: Off"'

  # (1) the classifier over canned `netstat -an -p tcp` output, header and a
  # non-LISTEN row included — and the port filter, so :2222 is not :22.
  netstat_lo='Active Internet connections (including servers)
Proto Recv-Q Send-Q  Local Address          Foreign Address        (state)
tcp4       0      0  127.0.0.1.22           *.*                    LISTEN
tcp6       0      0  ::1.22                 *.*                    LISTEN'
  netstat_wild='tcp4       0      0  *.22                   *.*                    LISTEN'
  netstat_lan='tcp4       0      0  192.168.1.25.22        *.*                    LISTEN'
  netstat_est='tcp4       0      0  192.168.1.25.22        192.168.1.88.51234     ESTABLISHED'
  netstat_other='tcp4       0      0  *.2222                 *.*                    LISTEN'
  chk 'classify loopback (v4+v6)' "$(printf '%s\n' "$netstat_lo" | classify)" loopback
  chk 'classify wildcard' "$(printf '%s\n' "$netstat_wild" | classify)" wildcard
  chk 'classify lan' "$(printf '%s\n' "$netstat_lan" | classify)" lan
  netstat_mapped='tcp6       0      0  ::ffff:127.0.0.1.22    *.*                    LISTEN'
  chk 'classify v4-mapped loopback' "$(printf '%s\n' "$netstat_mapped" | classify)" loopback
  chk 'classify ignores non-LISTEN rows' "$(printf '%s\n' "$netstat_est" | classify)" none
  chk 'classify ignores another port' "$(printf '%s\n' "$netstat_other" | classify)" none
  chk 'classify worst-wins' "$(printf '%s\n%s\n' "$netstat_lo" "$netstat_wild" | classify)" wildcard

  # (2) arm on a box whose Remote Login is ON: the system service goes out
  # and its prior state is recorded, because revert has to restore it.
  "${base[@]}" --remote-login-cmd "$on" arm >"$stage/arm-on.out" 2>&1
  chk 'arm writes the loopback plist' \
    "$([[ -f "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo yes || echo no)" yes
  chk 'the plist binds both loopback families' \
    "$(grep -c 'ListenAddress=127.0.0.1\|ListenAddress=::1' "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist")" 2
  chk 'the plist does NOT rely on sshd_config for the bind' \
    "$(grep -c '\-o' "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist")" 2
  chk 'arm creates host keys first' "$(grep -c 'WOULD RUN: ssh-keygen -A' "$stage/arm-on.out")" 1
  chk 'arm boots out the system sshd when Remote Login was on' \
    "$(grep -c 'WOULD RUN: launchctl bootout system/com.openssh.sshd' "$stage/arm-on.out")" 1
  chk 'arm records the prior Remote Login state' \
    "$(awk -F= '$1 == "remote_login_was" { print $2 }' "$stage/var/db/proxenos-loopback-sshd/state.env")" on

  # (3) revert restores what arm recorded — ON goes back on…
  "${base[@]}" revert >"$stage/revert-on.out" 2>&1
  chk 'revert re-enables the system sshd it disabled' \
    "$(grep -c 'WOULD RUN: launchctl enable system/com.openssh.sshd' "$stage/revert-on.out")" 1
  chk 'revert removes the loopback plist' \
    "$([[ -f "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo yes || echo no)" no

  # …and OFF stays off: a box that never ran sshd (thor) must not have its
  # system sshd touched by arm, nor be OPENED by the revert.
  "${base[@]}" --remote-login-cmd "$off" arm >"$stage/arm-off.out" 2>&1
  chk 'arm leaves an already-off Remote Login alone' \
    "$(grep -c 'com.openssh.sshd' "$stage/arm-off.out" || true)" 0
  chk 'arm still installs the loopback daemon when Remote Login was off' \
    "$(grep -c 'WOULD RUN: launchctl bootstrap system' "$stage/arm-off.out")" 1
  "${base[@]}" revert >"$stage/revert-off.out" 2>&1
  chk 'revert does not enable an sshd that was never on' \
    "$(grep -c 'launchctl enable system/com.openssh.sshd' "$stage/revert-off.out" || true)" 0

  # An unreadable Remote Login state is refused BEFORE anything is touched:
  # a revert that cannot know the prior state is worse than no flip.
  rm -rf "${stage:?}/var" "${stage:?}/Library"
  if "${base[@]}" --remote-login-cmd 'echo "Remote Login: Unknown"' arm >/dev/null 2>&1; then
    chk 'arm refuses an unreadable Remote Login state' passed refused
  else
    chk 'arm refuses an unreadable Remote Login state' ok ok
  fi
  chk 'the refused arm wrote nothing' \
    "$([[ -e "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist" ]] && echo yes || echo no)" no

  # (4) verify: wildcard is refused and unmarked; loopback marks and cancels.
  wild='printf "tcp4 0 0 *.%s *.* LISTEN\n" "$1"'
  lo='printf "tcp4 0 0 127.0.0.1.%s *.* LISTEN\n" "$1"'
  if "${base[@]}" --listen-cmd "$wild" verify >/dev/null 2>&1; then
    chk 'verify refuses a wildcard listener' passed refused
  else
    chk 'verify refuses a wildcard listener' ok ok
  fi
  chk 'a refused verify writes no marker' \
    "$([[ -f "$stage/var/db/proxenos-loopback-sshd/.loopback-verified" ]] && echo yes || echo no)" no
  "${base[@]}" --listen-cmd "$lo" verify >"$stage/verify-ok.out" 2>&1
  chk 'verify marks a loopback listener' \
    "$([[ -f "$stage/var/db/proxenos-loopback-sshd/.loopback-verified" ]] && echo yes || echo no)" yes
  chk 'verify cancels the dead-man' "$(grep -c 'dead-man cancelled' "$stage/verify-ok.out")" 1

  # (5) the dead-man: both paths, both gated on the marker.
  "${base[@]}" deadman >"$stage/deadman.out" 2>&1
  chk 'deadman arms a detached timer' "$(grep -c 'WOULD RUN: nohup sh -c "sleep 900' "$stage/deadman.out")" 1
  chk 'deadman writes the boot plist' \
    "$([[ -f "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback-deadman.plist" ]] && echo yes || echo no)" yes
  chk 'both dead-man paths are gated on the marker' \
    "$(grep -c "$stage/var/db/proxenos-loopback-sshd/.loopback-verified" \
        "$stage/deadman.out" "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback-deadman.plist" \
        | awk -F: '{s+=$2} END {print (s >= 2 ? "yes" : "no")}')" yes

  # (5b) the dead-man's two paths must execute the DURABLE copy: the temp
  # copy this process runs from is deleted when it exits, and $TMPDIR does
  # not survive a reboot — pointing the paths there made the dead-man a
  # silent no-op, the exact failure it exists to prevent.
  durable="$stage/usr/local/sbin/proxenos-loopback-sshd"
  chk 'deadman installs a durable copy' "$([[ -f "$durable" ]] && echo yes || echo no)" yes
  chk 'the detached timer executes the durable copy' "$(grep -c "$durable' revert" "$stage/deadman.out")" 1
  chk 'the boot plist executes the durable copy' \
    "$(grep -c "$durable' revert" "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback-deadman.plist")" 1
  chk 'no dead-man path references the temp self-copy' \
    "$(grep -c 'proxenos-loopback-sshd\.[A-Za-z0-9]\{6\}' "$stage/deadman.out" \
        "$stage/Library/LaunchDaemons/systems.proxenos.sshd-loopback-deadman.plist" \
       | awk -F: '{s+=$2} END {print s}')" 0

  # Cancelling what is not armed is success, not an abort: a launchd job that
  # was never bootstrapped fails, and under `set -euo pipefail` that aborted
  # `revert` after the plist was removed and `verify` after the marker was
  # written.
  "${base[@]}" cancel >/dev/null 2>&1
  if "${base[@]}" cancel >"$stage/cancel-cold.out" 2>&1; then
    chk 'cancel on a never-armed box succeeds' ok ok
  else
    chk 'cancel on a never-armed box succeeds' aborted ok
  fi

  # A BARE --dry-run is a true preview: it must write NOTHING. Run without
  # --prefix, unprivileged, so a broken guard cannot plant a live RunAtLoad
  # plist — it can only fail loudly on /Library/LaunchDaemons (EACCES).
  real_plist=/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist
  if [[ -e "$real_plist" ]]; then
    skipped=$((skipped + 1))
    printf 'SKIP  bare --dry-run writes nothing (this box already has %s)\n' "$real_plist"
  else
    if "$0" --dry-run --remote-login-cmd "$off" arm >"$stage/preview.out" 2>&1; then
      chk 'a bare --dry-run arm succeeds without writing' \
        "$([[ -e "$real_plist" ]] && echo wrote || echo clean)" clean
      chk 'a bare --dry-run arm says what it WOULD write' \
        "$(grep -c "WOULD WRITE: $real_plist" "$stage/preview.out")" 1
      chk 'a bare --dry-run arm runs no privileged command' \
        "$(grep -c '^WROTE ' "$stage/preview.out" || true)" 0
    else
      chk 'a bare --dry-run arm succeeds without writing' "aborted: $(tail -1 "$stage/preview.out")" clean
    fi
  fi

  # (6) input validation.
  for bad in '22;true' 70000 0 abc; do
    if "${base[@]}" --port "$bad" status >/dev/null 2>&1; then
      chk "--port '$bad' is refused" passed refused
    else
      chk "--port '$bad' is refused" ok ok
    fi
  done
  if "${base[@]}" arm revert >/dev/null 2>&1; then
    chk 'two verbs are refused' passed refused
  else
    chk 'two verbs are refused' ok ok
  fi

  printf '\nloopback-sshd-macos self-test: %d checks (%d skipped), %s\n' "$checks" "$skipped" "$([[ $fail == 0 ]] && echo OK || echo FAILED)"
  self_test_done=1
  exit "$fail"
fi

[[ -n "$verb" ]] || usage
case "$verb" in
  arm) do_arm ;;
  verify) do_verify ;;
  revert) do_revert ;;
  deadman) do_deadman ;;
  cancel) do_cancel ;;
  status) do_status ;;
esac
