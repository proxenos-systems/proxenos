#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/4.6 P4-56 — the SSH_ASKPASS the held upstream ssh-agent runs to
# CONFIRM a signature for a `-c` key. It is the instrument that makes G6's
# in-flight ordering assertable: it records its own pid and the prompt (which
# names the key's fingerprint — `ssh-agent.c` confirm_key: "Allow use of key
# …?\nKey fingerprint SHA256:…."), stamps that the request REACHED the agent
# (so "contacted" and "answered" stay separable), then BLOCKS reading a fifo
# until the leg driver releases it.
#
# The answer is read by `readpass.c` ask_permission: a NONZERO exit denies; an
# exit 0 with empty stdout (or "yes") allows. So this prints nothing and exits
# 0 once released — the agent then signs into a task the sweep has already
# cancelled.
#
# ssh-agent invokes this with SSH_ASKPASS_REQUIRE=force and no DISPLAY, so it
# runs headless. HOLD_DIR names the fifo + the stamps; the agent inherits it
# from its own environment (hold-agent.sh exports it into the agent process).
set -euo pipefail

: "${HOLD_DIR:?hold-askpass: HOLD_DIR must name the hold directory}"

now_iso() {
  # GNU date has %N (nanoseconds); BSD/macOS does not — fall back to second
  # precision so the self-test runs on either box (the real hold is on K,
  # a Fedora seat, where %N works).
  local t
  t="$(date -u +%Y-%m-%dT%H:%M:%S.%NZ 2>/dev/null || true)"
  case "$t" in
    *N* | '') date -u +%Y-%m-%dT%H:%M:%SZ ;;
    *) printf '%s\n' "$t" ;;
  esac
}

# The pid and the prompt first, the stamp LAST and atomically: the driver
# treats entered.stamp as "the hold is live — the pid and prompt are there".
printf '%s\n' "$$" >"$HOLD_DIR/askpass.pid"
printf '%s\n' "${1:-<no prompt>}" >"$HOLD_DIR/prompt.txt"
now_iso >"$HOLD_DIR/entered.stamp.tmp"
mv -f "$HOLD_DIR/entered.stamp.tmp" "$HOLD_DIR/entered.stamp"

# Block until the leg releases us (a write to the fifo). `cat` on a fifo waits
# for a writer; the driver writes after the revocation has installed and the
# sweep has closed the connection.
cat "$HOLD_DIR/release.fifo" >/dev/null

now_iso >"$HOLD_DIR/released.stamp"
exit 0
