#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/4.6 P4-56 — the held-upstream ssh-agent on K (the key-holding seat).
#
# G6's sharp end is the IN-FLIGHT ordering: a signature is past the verdict
# and the key record, held at the upstream, when the revocation installs and
# the sweep closes the connection — and no signature is released, before OR
# after the upstream is let go. To make "held" a real state the leg controls,
# the upstream is a DEDICATED ssh-agent whose leg key is `-c` (confirm), and
# whose SSH_ASKPASS (hold-askpass.sh) blocks on a fifo. The driver arms the
# hold, dials, watches the attributed close, then releases the fifo — and the
# agent signs into a cancelled task.
#
#   hold-agent.sh start  --sock PATH --hold-dir DIR --confirm-key FILE
#                        [--plain-key FILE ...]
#       Start a dedicated `ssh-agent -D` on --sock with hold-askpass.sh forced
#       as SSH_ASKPASS, add the confirm key with `-c` and any plain keys
#       without, and write the pid. Idempotent per --sock (refuses a live one).
#   hold-agent.sh arm    --hold-dir DIR      # (re)create the fifo + clear stamps
#   hold-agent.sh release --hold-dir DIR     # let the held signature proceed
#   hold-agent.sh stop   --sock PATH --hold-dir DIR
#   hold-agent.sh --self-test                # H2: prove block+release on a throwaway agent
#
# The agent is single-threaded, so while one confirm signature is held it
# answers nothing else — the leg is serial by construction, which is exactly
# what the in-flight assertion needs.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
askpass="$here/hold-askpass.sh"

die() { printf 'hold-agent: %s\n' "$*" >&2; exit 2; }

now_iso() {
  local t
  t="$(date -u +%Y-%m-%dT%H:%M:%S.%NZ 2>/dev/null || true)"
  case "$t" in
    *N* | '') date -u +%Y-%m-%dT%H:%M:%SZ ;;
    *) printf '%s\n' "$t" ;;
  esac
}

arm_holddir() {
  local dir="$1"
  mkdir -p "$dir"
  rm -f "$dir/release.fifo" "$dir/entered.stamp" "$dir/released.stamp" "$dir/prompt.txt"
  mkfifo "$dir/release.fifo"
}

cmd_start() {
  local sock="" holddir="" confirm="" plain=()
  while (($#)); do
    case "$1" in
      --sock) sock="${2:?}"; shift 2 ;;
      --hold-dir) holddir="${2:?}"; shift 2 ;;
      --confirm-key) confirm="${2:?}"; shift 2 ;;
      --plain-key) plain+=("${2:?}"); shift 2 ;;
      *) die "start: unknown argument $1" ;;
    esac
  done
  [[ -n "$sock" && -n "$holddir" && -n "$confirm" ]] || die "start needs --sock, --hold-dir and --confirm-key"
  [[ -S "$sock" ]] && die "a socket already exists at $sock — stop the old agent first"
  [[ -x "$askpass" ]] || die "hold-askpass.sh is not executable at $askpass"
  arm_holddir "$holddir"

  # The dedicated agent: -D (foreground/no-fork) so we own its lifetime, on
  # its own socket, with the blocking askpass FORCED even with no DISPLAY.
  HOLD_DIR="$holddir" SSH_ASKPASS="$askpass" SSH_ASKPASS_REQUIRE=force DISPLAY= \
    ssh-agent -D -a "$sock" >/dev/null 2>&1 &
  local pid=$!
  echo "$pid" >"$holddir/agent.pid"
  # Wait for the socket to appear.
  local i=0
  while [[ ! -S "$sock" ]]; do
    ((i++)); ((i > 100)) && die "the agent did not create $sock"
    sleep 0.05
  done

  SSH_AUTH_SOCK="$sock" ssh-add -c "$confirm" >/dev/null 2>&1 || die "ssh-add -c $confirm failed"
  for k in "${plain[@]}"; do
    SSH_AUTH_SOCK="$sock" ssh-add "$k" >/dev/null 2>&1 || die "ssh-add $k failed"
  done
  printf 'hold-agent: started pid %s on %s (confirm %s, %d plain)\n' "$pid" "$sock" "$(basename "$confirm")" "${#plain[@]}" >&2
}

cmd_arm() {
  local holddir=""
  while (($#)); do case "$1" in --hold-dir) holddir="${2:?}"; shift 2 ;; *) die "arm: unknown argument $1" ;; esac; done
  [[ -n "$holddir" ]] || die "arm needs --hold-dir"
  arm_holddir "$holddir"
  printf 'hold-agent: armed %s (fifo fresh, stamps cleared)\n' "$holddir" >&2
}

cmd_release() {
  local holddir=""
  while (($#)); do case "$1" in --hold-dir) holddir="${2:?}"; shift 2 ;; *) die "release: unknown argument $1" ;; esac; done
  [[ -n "$holddir" ]] || die "release needs --hold-dir"
  [[ -p "$holddir/release.fifo" ]] || die "no fifo at $holddir/release.fifo (armed?)"
  now_iso >"$holddir/release.requested.stamp"
  # A single writer unblocks the askpass's `cat`.
  printf 'go\n' >"$holddir/release.fifo"
  printf 'hold-agent: released %s\n' "$holddir" >&2
}

cmd_stop() {
  local sock="" holddir=""
  while (($#)); do
    case "$1" in
      --sock) sock="${2:?}"; shift 2 ;;
      --hold-dir) holddir="${2:?}"; shift 2 ;;
      *) die "stop: unknown argument $1" ;;
    esac
  done
  [[ -n "$holddir" ]] || die "stop needs --hold-dir"
  if [[ -f "$holddir/agent.pid" ]]; then
    local pid; pid="$(cat "$holddir/agent.pid")"
    kill "$pid" 2>/dev/null || true
  fi
  [[ -n "$sock" ]] && rm -f "$sock"
  rm -f "$holddir/release.fifo"
  printf 'hold-agent: stopped\n' >&2
}

SELFTEST_ROOT=""
self_test() {
  command -v ssh-agent >/dev/null || die "self-test needs ssh-agent"
  command -v ssh-keygen >/dev/null || die "self-test needs ssh-keygen"
  command -v ssh-add >/dev/null || die "self-test needs ssh-add"
  local root; root="$(mktemp -d)"
  SELFTEST_ROOT="$root"
  trap 'kill "$(cat "$SELFTEST_ROOT/hd/agent.pid" 2>/dev/null)" 2>/dev/null || true; rm -rf "$SELFTEST_ROOT"' EXIT
  local sock="$root/agent.sock" hd="$root/hd"
  ssh-keygen -q -t ed25519 -N "" -C confirm -f "$root/confirm" </dev/null
  ssh-keygen -q -t ed25519 -N "" -C control -f "$root/control" </dev/null

  cmd_start --sock "$sock" --hold-dir "$hd" --confirm-key "$root/confirm" --plain-key "$root/control"

  # A plain (non-confirm) key signs immediately (the baseline).
  local t0 t1
  t0=$(date +%s)
  printf 'baseline\n' | SSH_AUTH_SOCK="$sock" ssh-keygen -Y sign -f "$root/control.pub" -n m46-selftest >"$root/control.sig" 2>"$root/control.err" \
    || die "the control key did not sign: $(cat "$root/control.err")"
  t1=$(date +%s)
  (( t1 - t0 <= 5 )) || die "the control key took $((t1 - t0)) s — not immediate"

  # The confirm key BLOCKS: run the sign in the background, prove entered.stamp
  # appears and the sign is still pending, then release and prove it completes.
  ( printf 'held\n' | SSH_AUTH_SOCK="$sock" ssh-keygen -Y sign -f "$root/confirm.pub" -n m46-selftest >"$root/confirm.sig" 2>"$root/confirm.err"; echo $? >"$root/confirm.rc" ) &
  local signpid=$!
  local i=0
  while [[ ! -f "$hd/entered.stamp" ]]; do
    ((i++)); ((i > 100)) && die "the confirm sign never reached the askpass (entered.stamp absent) — SSH_ASKPASS_REQUIRE=force may not force headless on this OS (OQ2)"
    sleep 0.05
  done
  kill -0 "$signpid" 2>/dev/null || die "the confirm sign returned WITHOUT a release — the hold did not block (OQ2)"
  [[ ! -f "$root/confirm.rc" ]] || die "the confirm sign completed before release"

  cmd_release --hold-dir "$hd"
  wait "$signpid"
  [[ -f "$hd/released.stamp" ]] || die "no released.stamp after the fifo write"
  [[ "$(cat "$root/confirm.rc")" == 0 ]] || die "the released confirm sign failed: $(cat "$root/confirm.err")"
  [[ -s "$root/confirm.sig" ]] || die "the released confirm sign produced no signature"

  cmd_stop --sock "$sock" --hold-dir "$hd"
  printf 'hold-agent self-test: OK (control signs immediately; the confirm key blocks at the askpass, entered.stamp appears, and releases on the fifo with a valid signature)\n'
}

main() {
  local sub="${1:-}"
  [[ -n "$sub" ]] && shift || true
  case "$sub" in
    start) cmd_start "$@" ;;
    arm) cmd_arm "$@" ;;
    release) cmd_release "$@" ;;
    stop) cmd_stop "$@" ;;
    --self-test) self_test ;;
    *) die "usage: hold-agent.sh start|arm|release|stop|--self-test" ;;
  esac
}

main "$@"
