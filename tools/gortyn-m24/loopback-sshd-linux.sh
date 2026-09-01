#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/2.4 P2-16 — flip a Linux seat's sshd to loopback-only, reversibly.
#
# After the mesh bridge is proven on a seat, its LAN sshd stops being a
# reachable surface: the only way in becomes `ProxyCommand proxenos-ssh dial`
# over the envelope-gated mesh, and sshd listens on 127.0.0.1 / ::1 alone.
# This script performs that flip on ONE box and can always undo it.
#
#   loopback-sshd-linux.sh arm      # write the drop-in, restart, (dead-man first!)
#   loopback-sshd-linux.sh verify   # loopback-only? then mark verified + cancel the dead-man
#   loopback-sshd-linux.sh revert   # remove the drop-in, restart, unmark
#   loopback-sshd-linux.sh deadman  # arm a revert timer AND a boot-time revert
#   loopback-sshd-linux.sh cancel   # cancel both (what `verify` does on success)
#   loopback-sshd-linux.sh status   # what is installed, what is listening
#   loopback-sshd-linux.sh --self-test   # hermetic; touches no box
#
# Options: [--port N] [--owner service|socket] [--deadman-minutes N]
#          [--prefix DIR] [--dry-run] [--listen-cmd CMD] [--unit-state-cmd CMD]
#
# WHERE THE BIND LIVES. Under plain `sshd.service`, `ListenAddress` in
# sshd_config decides. Under socket activation (`sshd.socket` / `ssh.socket`)
# systemd owns the listening socket and sshd_config's ListenAddress is
# IGNORED — the drop-in must be on the socket unit's `ListenStream`. Arming
# the wrong one leaves the box wide open while every local check says
# "loopback". `arm` detects the owner and records it; `--owner` overrides.
#
# THE DEAD-MAN. `arm` without `deadman` first is how a seat is stranded. The
# dead-man is two independent revert paths, both gated on the verified
# marker: a transient `systemd-run --on-active` timer (the operator lost the
# session) and a boot-time unit (the box rebooted while flipped). `verify`
# removes both, and only after the listening set is actually loopback-only.
#
# NEVER EDIT A RUNNING SCRIPT: bash reads its input by byte offset, so an
# in-flight edit corrupts the run. This script copies itself into /run and
# re-executes from there before it touches anything.
#
# The GATE is not this script — it is `tools/fleet/scan-ssh-exposure.sh
# --expect-loopback` from OFF the box, which is the only vantage that can
# prove the port does not answer. `verify` is the local half.
set -euo pipefail

orig_args=("$@")
verb=""
port=22
owner_override=""
deadman_minutes=15
prefix=""
dry_run=0
self_test=0
listen_cmd=""
unit_state_cmd=""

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
    --owner) owner_override="${2:?}"; shift 2 ;;
    --deadman-minutes) deadman_minutes="${2:?}"; shift 2 ;;
    --prefix) prefix="${2:?}"; shift 2 ;;
    --dry-run) dry_run=1; shift ;;
    --listen-cmd) listen_cmd="${2:?}"; shift 2 ;;
    --unit-state-cmd) unit_state_cmd="${2:?}"; shift 2 ;;
    --self-test) self_test=1; shift ;;
    -h|--help) usage ;;
    *) echo "error: unknown argument: $1" >&2; usage ;;
  esac
done

# `$port` is interpolated into a config file and a systemd unit: a number.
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
case "${owner_override:-service}" in service|socket) ;; *) echo "error: --owner is service|socket" >&2; exit 2 ;; esac

# ---- self-copy: never run from a file that may be edited under us ----
if [[ "$self_test" == 0 && "$dry_run" == 0 && -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]]; then
  rundir="/run"
  [[ -w "$rundir" ]] || rundir="${TMPDIR:-/tmp}"
  copy="$(mktemp "$rundir/proxenos-loopback-sshd.XXXXXX")"
  cat "$0" >"$copy"
  chmod 0700 "$copy"
  PROXENOS_LOOPBACK_SELF_COPY="$copy" exec "$copy" "${orig_args[@]}"
fi
# shellcheck disable=SC2064  # the path is fixed at trap time, deliberately
[[ -z "${PROXENOS_LOOPBACK_SELF_COPY:-}" ]] || trap "rm -f '${PROXENOS_LOOPBACK_SELF_COPY}'" EXIT
# The trap is safe ONLY because the dead-man does not reference this copy:
# `deadman` installs its own DURABLE copy (below) and registers the units
# against that. Pointing the units at the /run copy made the whole dead-man a
# no-op — the trap deleted it the moment `deadman` returned — and /run is a
# tmpfs, so a reboot would have emptied it anyway.

# ---- paths (every one reroutable under --prefix for the self-test) ----
p() { printf '%s%s\n' "$prefix" "$1"; }
DROPIN="$(p /etc/ssh/sshd_config.d/10-proxenos-loopback.conf)"
MARKER="$(p /etc/ssh/sshd_config.d/.loopback-verified)"
STATE="$(p /etc/ssh/sshd_config.d/.loopback-state)"
BOOT_UNIT="$(p /etc/systemd/system/proxenos-loopback-deadman-boot.service)"
# Where the dead-man's two paths find this script: a real filesystem, not
# the tmpfs the self-copy lives on. `cancel` removes it.
DURABLE="$(p /usr/local/sbin/proxenos-loopback-sshd)"
DEADMAN_UNIT="proxenos-loopback-deadman"

run() {
  if [[ "$dry_run" == 1 ]]; then printf 'WOULD RUN: %s\n' "$*"; return 0; fi
  "$@"
}
# Best-effort teardown: a unit that was never loaded, or a timer that already
# fired and removed itself, exits nonzero — and under `set -euo pipefail` that
# aborted `revert` after it had restarted sshd, and `verify` after it had
# written the marker. Cancelling something that is not there is success.
run_ok() { run "$@" || true; }
# A bare `--dry-run` is a TRUE preview: it writes nothing. Under `--prefix`
# (a rerouted throwaway root, which is what the self-test uses) the writes do
# happen, so the fixture can be asserted. Without this split, `--dry-run arm`
# planted a live drop-in — or a live RunAtLoad plist on the macOS twin — while
# printing "WOULD RUN" and telling the operator nothing had changed.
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

# `systemctl is-active <unit>` for each candidate, or the seam's answer.
unit_state() {
  if [[ -n "$unit_state_cmd" ]]; then bash -c "$unit_state_cmd" -- "$1"; return; fi
  systemctl is-active "$1" 2>/dev/null || true
}

# Which unit owns the listening socket. Distros disagree on the names
# (Fedora `sshd.*`, Debian `ssh.*`), so both are probed; a socket unit that
# is active WINS, because sshd_config's ListenAddress is dead under it.
SOCKET_UNIT=""
SERVICE_UNIT=""
OWNER=""
# Sets the three globals. NOT a value-returning function on purpose: called in
# a command substitution it would detect inside a subshell and the unit names
# would never reach the caller — which left `systemctl restart` with an empty
# argument after the drop-in had already been written (caught by the self-test).
detect_owner() {
  local u
  SOCKET_UNIT=""
  SERVICE_UNIT=""
  for u in sshd.socket ssh.socket; do
    if [[ "$(unit_state "$u")" == "active" ]]; then SOCKET_UNIT="$u"; break; fi
  done
  for u in sshd.service ssh.service; do
    if [[ "$(unit_state "$u")" == "active" ]]; then SERVICE_UNIT="$u"; break; fi
  done
  [[ -n "$SERVICE_UNIT" ]] || SERVICE_UNIT="sshd.service"
  if [[ -n "$owner_override" ]]; then OWNER="$owner_override"
  elif [[ -n "$SOCKET_UNIT" ]]; then OWNER="socket"
  else OWNER="service"; fi
}

# The listening set, classified BY ADDRESS — the same rule as
# tools/fleet/scan-ssh-exposure.sh, which stays the authority (this is the
# on-box half; the scanner's off-box leg is the gate).
listen_rows() {
  if [[ -n "$listen_cmd" ]]; then bash -c "$listen_cmd" -- "$port"; return; fi
  ss -ltnH "sport = :$port"
}
classify() {
  awk '
    BEGIN { rank["loopback"]=1; rank["lan"]=2; rank["wildcard"]=3; worst="" }
    function note(cls) { if (rank[cls] > rank[worst]) worst = cls }
    { addr = $4; sub(/:[0-9]+$/, "", addr); if (addr == "") next
      sub(/^\[/, "", addr); sub(/\]$/, "", addr)
      if (addr == "::1" || addr ~ /^127\./ || addr ~ /^::ffff:127\./) note("loopback")
      else if (addr == "0.0.0.0" || addr == "::" || addr == "*") note("wildcard")
      else note("lan") }
    END { print (worst == "" ? "none" : worst) }
  '
}

socket_dropin() {
  [[ -n "$SOCKET_UNIT" ]] || SOCKET_UNIT="sshd.socket"
  p "/etc/systemd/system/${SOCKET_UNIT}.d/10-proxenos-loopback.conf"
}

do_arm() {
  detect_owner
  local owner="$OWNER"
  if [[ -e "$MARKER" ]]; then
    echo "note: a verified marker is already present; arming again" >&2
  fi
  write_file "$STATE" "owner=$owner
socket_unit=${SOCKET_UNIT:-}
service_unit=${SERVICE_UNIT}
port=$port
"
  if [[ "$owner" == "socket" ]]; then
    # systemd owns the bind: ListenStream must be CLEARED before it is set,
    # or the drop-in only appends to the wildcard the vendor unit declares.
    write_file "$(socket_dropin)" "[Socket]
ListenStream=
ListenStream=127.0.0.1:${port}
ListenStream=[::1]:${port}
"
    run systemctl daemon-reload
    run systemctl restart "${SOCKET_UNIT:-sshd.socket}"
  else
    write_file "$DROPIN" "# gortyn/2.4 P2-16: this seat is reachable over the Proxenos mesh only.
# Revert with tools/gortyn-m24/loopback-sshd-linux.sh revert.
ListenAddress 127.0.0.1
ListenAddress ::1
"
    run restorecon -F "$DROPIN"
    run sshd -t
    run systemctl restart "$SERVICE_UNIT"
  fi
  printf 'ARMED (%s owns the bind); now run: verify\n' "$owner"
}

do_revert() {
  local owner="service"
  if [[ -e "$STATE" ]]; then
    # shellcheck disable=SC1090
    owner="$(awk -F= '$1 == "owner" { print $2 }' "$STATE")"
    SOCKET_UNIT="$(awk -F= '$1 == "socket_unit" { print $2 }' "$STATE")"
    SERVICE_UNIT="$(awk -F= '$1 == "service_unit" { print $2 }' "$STATE")"
  fi
  [[ -n "$SERVICE_UNIT" ]] || SERVICE_UNIT="sshd.service"
  remove_file "$DROPIN"
  remove_file "$(socket_dropin)"
  remove_file "$MARKER"
  remove_file "$STATE"
  if [[ "$owner" == "socket" ]]; then
    run systemctl daemon-reload
    run systemctl restart "${SOCKET_UNIT:-sshd.socket}"
  else
    run sshd -t
    run systemctl restart "$SERVICE_UNIT"
  fi
  do_cancel
  printf 'REVERTED (the LAN listener is back)\n'
}

do_verify() {
  local class rows
  rows="$(listen_rows)"
  class="$(printf '%s\n' "$rows" | classify)"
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
  # Two independent paths, both undone by `verify`: a timer for a lost
  # session, a boot unit for a reboot while flipped. Both are gated on the
  # marker, so a verified seat survives either firing.
  # Install the durable copy FIRST: both paths below execute it, and the
  # /run copy this process runs from is deleted when it exits.
  local self="$DURABLE"
  if previewing; then
    printf 'WOULD WRITE: %s\n' "$DURABLE"
  else
    mkdir -p "$(dirname "$DURABLE")"
    cat "${PROXENOS_LOOPBACK_SELF_COPY:-$0}" >"$DURABLE"
    chmod 0700 "$DURABLE"
    printf 'WROTE %s\n' "$DURABLE"
  fi
  run systemd-run --unit "$DEADMAN_UNIT" --on-active "${deadman_minutes}min" \
    /bin/sh -c "[ -e '$MARKER' ] || '$self' revert"
  write_file "$BOOT_UNIT" "[Unit]
Description=Proxenos loopback-sshd dead-man (revert an unverified flip at boot)
After=network.target

[Service]
Type=oneshot
ExecStart=/bin/sh -c \"[ -e '$MARKER' ] || '$self' revert\"

[Install]
WantedBy=multi-user.target
"
  run systemctl daemon-reload
  run systemctl enable proxenos-loopback-deadman-boot.service
  printf 'DEAD-MAN armed: revert in %s min unless verified, and again at boot.\n' "$deadman_minutes"
  printf 'Both paths execute %s (installed above); `cancel` removes it.\n' "$self"
}

do_cancel() {
  run_ok systemctl stop "${DEADMAN_UNIT}.timer"
  run_ok systemctl reset-failed "$DEADMAN_UNIT"
  if [[ -e "$BOOT_UNIT" ]]; then
    run_ok systemctl disable proxenos-loopback-deadman-boot.service
    remove_file "$BOOT_UNIT"
    run_ok systemctl daemon-reload
  fi
  remove_file "$DURABLE"
  printf 'dead-man cancelled\n'
}

do_status() {
  detect_owner
  printf 'bind owner:   %s (socket=%s service=%s)\n' "$OWNER" "${SOCKET_UNIT:-none}" "$SERVICE_UNIT"
  printf 'drop-in:      %s\n' "$([[ -e "$DROPIN" ]] && echo present || echo absent)"
  printf 'socket drop-in: %s\n' "$([[ -e "$(socket_dropin)" ]] && echo present || echo absent)"
  printf 'verified:     %s\n' "$([[ -e "$MARKER" ]] && echo yes || echo no)"
  printf 'boot dead-man: %s\n' "$([[ -e "$BOOT_UNIT" ]] && echo armed || echo absent)"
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
  stage="$(mktemp -d "${TMPDIR:-/tmp}/loopback-linux-self-test.XXXXXX")"
  # bash 3.2 (macOS) reports a `set -u` abort as exit 0 once an EXIT trap
  # has run, so an aborted self-test would read as passed; the summary
  # line is the sentinel and its absence is exit 70 on every bash.
  self_test_done=0
  self_test_exit() {
    rm -rf "$stage"
    if [[ $self_test_done != 1 ]]; then
      printf 'loopback-sshd-linux self-test ABORTED before its summary\n' >&2
      exit 70
    fi
  }
  trap self_test_exit EXIT
  me="$0"
  base=("$me" --prefix "$stage" --dry-run)

  # (1) the classifier, over canned `ss -ltnH` rows.
  chk 'classify loopback' "$(printf 'LISTEN 0 128 127.0.0.1:22 0.0.0.0:*\n' | classify)" loopback
  chk 'classify loopback6' "$(printf 'LISTEN 0 128 [::1]:22 [::]:*\n' | classify)" loopback
  chk 'classify wildcard' "$(printf 'LISTEN 0 128 0.0.0.0:22 0.0.0.0:*\n' | classify)" wildcard
  chk 'classify lan' "$(printf 'LISTEN 0 128 192.168.1.21:22 0.0.0.0:*\n' | classify)" lan
  chk 'classify v4-mapped loopback' "$(printf 'LISTEN 0 128 [::ffff:127.0.0.1]:22 [::]:*\n' | classify)" loopback
  chk 'classify worst-wins' "$(printf 'LISTEN 0 128 127.0.0.1:22 0.0.0.0:*\nLISTEN 0 128 0.0.0.0:22 0.0.0.0:*\n' | classify)" wildcard
  chk 'classify empty' "$(printf '' | classify)" none

  # (2) service-owned arm writes the sshd_config drop-in, NOT a socket one.
  none_active='echo inactive'
  "${base[@]}" --unit-state-cmd "$none_active" arm >"$stage/arm.out" 2>&1
  chk 'service arm writes the sshd_config drop-in' \
    "$([[ -f "$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo yes || echo no)" yes
  chk 'service arm binds both families' \
    "$(grep -c '^ListenAddress' "$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf")" 2
  chk 'service arm writes no socket drop-in' \
    "$(find "$stage/etc/systemd" -name '10-proxenos-loopback.conf' 2>/dev/null | wc -l | tr -d ' ')" 0
  chk 'service arm restarts the service' \
    "$(grep -c 'WOULD RUN: systemctl restart sshd.service' "$stage/arm.out")" 1

  # (3) socket-owned arm writes the SOCKET drop-in and clears ListenStream —
  # under socket activation sshd_config's ListenAddress is dead, and a
  # drop-in that only appends leaves the wildcard bind in place.
  rm -rf "${stage:?}/etc"
  socket_active='[ "$1" = sshd.socket ] && echo active || echo inactive'
  "${base[@]}" --unit-state-cmd "$socket_active" arm >"$stage/arm-socket.out" 2>&1
  sock="$stage/etc/systemd/system/sshd.socket.d/10-proxenos-loopback.conf"
  chk 'socket arm writes the socket drop-in' "$([[ -f "$sock" ]] && echo yes || echo no)" yes
  chk 'socket arm clears ListenStream first' "$(head -2 "$sock" | tail -1)" 'ListenStream='
  chk 'socket arm writes no sshd_config drop-in' \
    "$([[ -f "$stage/etc/ssh/sshd_config.d/10-proxenos-loopback.conf" ]] && echo yes || echo no)" no
  chk 'socket arm restarts the socket unit' \
    "$(grep -c 'WOULD RUN: systemctl restart sshd.socket' "$stage/arm-socket.out")" 1
  chk 'arm records the owner it detected' \
    "$(awk -F= '$1 == "owner" { print $2 }' "$stage/etc/ssh/sshd_config.d/.loopback-state")" socket

  # (4) verify: a wildcard listener is NOT marked and exits nonzero (the
  # dead-man must stay armed); a loopback one marks and cancels.
  wild='printf "LISTEN 0 128 0.0.0.0:%s 0.0.0.0:*\n" "$1"'
  lo='printf "LISTEN 0 128 127.0.0.1:%s 0.0.0.0:*\n" "$1"'
  if "${base[@]}" --listen-cmd "$wild" verify >"$stage/verify-bad.out" 2>&1; then
    chk 'verify refuses a wildcard listener' passed refused
  else
    chk 'verify refuses a wildcard listener' ok ok
  fi
  chk 'a refused verify writes no marker' \
    "$([[ -f "$stage/etc/ssh/sshd_config.d/.loopback-verified" ]] && echo yes || echo no)" no
  "${base[@]}" --listen-cmd "$lo" verify >"$stage/verify-ok.out" 2>&1
  chk 'verify marks a loopback listener' \
    "$([[ -f "$stage/etc/ssh/sshd_config.d/.loopback-verified" ]] && echo yes || echo no)" yes
  chk 'verify cancels the dead-man' "$(grep -c 'dead-man cancelled' "$stage/verify-ok.out")" 1

  # (5) the dead-man: both paths, both gated on the marker.
  "${base[@]}" deadman >"$stage/deadman.out" 2>&1
  chk 'deadman arms a transient timer' \
    "$(grep -c 'WOULD RUN: systemd-run --unit proxenos-loopback-deadman --on-active 15min' "$stage/deadman.out")" 1
  chk 'deadman writes the boot unit' \
    "$([[ -f "$stage/etc/systemd/system/proxenos-loopback-deadman-boot.service" ]] && echo yes || echo no)" yes
  chk 'both dead-man paths are gated on the marker' \
    "$(grep -c "$stage/etc/ssh/sshd_config.d/.loopback-verified" "$stage/deadman.out" "$stage/etc/systemd/system/proxenos-loopback-deadman-boot.service" | awk -F: '{s+=$2} END {print (s >= 2 ? "yes" : "no")}')" yes

  # (5b) the dead-man's two paths must execute the DURABLE copy: the /run
  # copy this process runs from is deleted when it exits, and /run is a
  # tmpfs a reboot empties — pointing the units there made the dead-man a
  # silent no-op, the exact failure it exists to prevent.
  durable="$stage/usr/local/sbin/proxenos-loopback-sshd"
  chk 'deadman installs a durable copy' "$([[ -f "$durable" ]] && echo yes || echo no)" yes
  chk 'the timer executes the durable copy' "$(grep -c "$durable' revert" "$stage/deadman.out")" 1
  chk 'the boot unit executes the durable copy' \
    "$(grep -c "$durable' revert" "$stage/etc/systemd/system/proxenos-loopback-deadman-boot.service")" 1
  chk 'no dead-man path references the /run self-copy' \
    "$(grep -c 'proxenos-loopback-sshd\.[A-Za-z0-9]\{6\}' "$stage/deadman.out" "$stage/etc/systemd/system/proxenos-loopback-deadman-boot.service" \
       | awk -F: '{s+=$2} END {print s}')" 0

  # (6) revert removes every artifact of the flip.
  "${base[@]}" revert >"$stage/revert.out" 2>&1
  left="$(find "$stage/etc" -name '*proxenos-loopback*' -o -name '.loopback-*' 2>/dev/null | wc -l | tr -d ' ')"
  chk 'revert leaves nothing behind' "$left" 0
  chk 'revert restarts sshd' "$(grep -c 'WOULD RUN: systemctl restart' "$stage/revert.out")" 1

  # Cancelling what is not armed — which is where `revert` has just left the
  # stage — is success, not an abort: a unit that is not loaded exits
  # nonzero, and under `set -euo pipefail` that aborted `revert` after sshd
  # had been restarted and `verify` after the marker had been written.
  if "${base[@]}" cancel >"$stage/cancel-cold.out" 2>&1; then
    chk 'cancel on a never-armed box succeeds' ok ok
  else
    chk 'cancel on a never-armed box succeeds' aborted ok
  fi

  # (6b) a BARE --dry-run is a true preview: it must write NOTHING. Run
  # without --prefix, unprivileged, so a broken guard cannot plant a file —
  # it can only fail loudly on /etc (EACCES), which is what this asserts.
  # The decision and the post-run check are in-process; the child runs bare
  # on purpose, so the path it would write is a parameter here rather than
  # something the child could be told to reroute.
  bare_dry_run_case() { # real_dropin
    local real_dropin="$1"
    if [[ -e "$real_dropin" ]]; then
      skipped=$((skipped + 1))
      printf 'SKIP  bare --dry-run writes nothing (this box already has %s)\n' "$real_dropin"
      return 0
    fi
    if "$0" --dry-run --unit-state-cmd 'echo inactive' arm >"$stage/preview.out" 2>&1; then
      chk 'a bare --dry-run arm succeeds without writing' \
        "$([[ -e "$real_dropin" ]] && echo wrote || echo clean)" clean
      chk 'a bare --dry-run arm says what it WOULD write' \
        "$(grep -c "WOULD WRITE: $real_dropin" "$stage/preview.out")" 1
      chk 'a bare --dry-run arm runs no privileged command' \
        "$(grep -c '^WROTE ' "$stage/preview.out" || true)" 0
    else
      chk 'a bare --dry-run arm succeeds without writing' "aborted: $(tail -1 "$stage/preview.out")" clean
    fi
  }
  bare_dry_run_case /etc/ssh/sshd_config.d/10-proxenos-loopback.conf
  # An ARMED box takes the skip branch, which no unarmed box ever reaches —
  # and which aborted under `set -u` on odin after its flip (M2.4 finding 9):
  # a planted drop-in simulates one, outside the $stage/etc that (6) counts.
  mkdir -p "$stage/armed-box" && : >"$stage/armed-box/10-proxenos-loopback.conf"
  before=$skipped
  bare_dry_run_case "$stage/armed-box/10-proxenos-loopback.conf"
  chk 'an already-armed box skips the bare dry-run, counted' "$((skipped - before))" 1

  # (7) input validation: what reaches a config file and a unit is a number.
  for bad in '22;true' 70000 0 abc; do
    if "${base[@]}" --port "$bad" status >/dev/null 2>&1; then
      chk "--port '$bad' is refused" passed refused
    else
      chk "--port '$bad' is refused" ok ok
    fi
  done
  if "${base[@]}" arm verify >/dev/null 2>&1; then
    chk 'two verbs are refused' passed refused
  else
    chk 'two verbs are refused' ok ok
  fi

  printf '\nloopback-sshd-linux self-test: %d checks (%d skipped), %s\n' "$checks" "$skipped" "$([[ $fail == 0 ]] && echo OK || echo FAILED)"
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
