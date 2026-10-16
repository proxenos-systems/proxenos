#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/2.3 P2-14 (G2) — the fleet SSH-exposure scanner.
#
# The BEFORE picture for the phase-2 rollout: for each fleet seat, is its
# sshd reachable from OFF the box, and what is it bound to ON the box? 2.3
# records the picture; 2.4's P2-16 flips the Linux/macOS seats to
# loopback-only and re-runs this with `--expect-loopback` as the gate.
#
#   tools/fleet/scan-ssh-exposure.sh [--port N] [--json] [--expect-loopback]
#                                    [--seat 'name os target [local] [via=<ssh-target>] [expect=open]']...
#                                    [--self-test]
#
# A seat spec is `name os ssh-target` plus optional markers: `local` (the
# operator's own box — the on-node leg runs in place) or `via=<ssh-target>`
# (gortyn/2.4 P2-16: after a seat's sshd is loopback-only, its LAN target
# still answers the EXTERNAL leg — that is the address whose :22 must be
# closed — but the on-node leg can no longer ssh there; `via` names the
# mesh alias the on-node leg rides instead). One `target` cannot serve both
# legs post-flip: a `<uuid>.mesh` target has no DNS and reads `unresolved`
# (fail-closed), a LAN target reads `error`. `via` never reaches the report.
# `expect=open` (gortyn/8.4, kickoff Q1) declares a seat whose sshd is meant
# to stay on the LAN (saga: the CI runner's access path): gate mode does not
# fail on its exposure, but still fails on any inconclusive leg and on legs
# that contradict each other (external `open` while the on-node table lists
# `none` or `loopback`), and the row reports its real class plus
# `"expect":"open"` — never a carve-out word. It is refused on a non-Windows
# seat (decision 9: the Linux/macOS seats keep the loopback posture); every
# marked seat prints an `EXEMPT:` line on stderr and is named in the JSON
# header's `"exempted"` list.
#
# Two legs per seat:
#   external — the seat's ssh target resolved through `ssh -G` (it may be a
#     `user@host`, or a ~/.ssh/config alias DNS knows nothing about), then
#     python3 connects to EVERY resolved address, v4 AND
#     v6 (the byzantion/1 M1.4 IPv6-escape lesson: a v4-only probe misses a
#     v6 listener entirely). `open` | `closed` | `absent` | `unresolved`
#     per family; in gate mode an inconclusive leg FAILS, because "could not
#     tell" must never read as "not exposed". `nmap -Pn` enriches into
#     staging when present, never required.
#   on-node — over `ssh <target>`: Linux `ss -ltnH 'sport = :<port>'`,
#     macOS `netstat -an -p tcp` filtered to the port's LISTEN rows — NOT
#     `lsof`: unprivileged `lsof -iTCP:22 -sTCP:LISTEN` cannot see the
#     listener launchd holds for sshd on macOS (fulla answered `open` from
#     off the box while lsof printed nothing; netstat showed `*.22`).
#     Classified BY ADDRESS only: 127.0.0.0/8 + `::1` -> loopback;
#     `0.0.0.0` / `*` / `[::]` -> wildcard; any other literal -> lan. Mixed
#     bindings: the WORST wins (wildcard > lan > loopback). A seat marked
#     `local` (the operator's own box) runs the on-node command in place —
#     no ssh to self, so a box with Remote Login off still classifies, and
#     an empty result there is a definite `none`. Windows (gortyn/8.4
#     P8-26, retiring 2.3's `n/a-windows` carve-out): over
#     tools/fleet/win-pwsh --batch, `hostname` then every LISTEN row of
#     `Get-NetTCPConnection` filtered to the port, printed `[addr]:port`,
#     then an `END listeners=<n>` sentinel counting every listener.
#     The rows are classified by the same address rules; a remote error, a
#     row in any other shape, a missing or zero sentinel, or a wrong
#     hostname is `error`. A Windows seat cannot be `local` (this script
#     runs in bash on the gate box).
#
# The raw `ss`/`netstat`/`nmap` lines (which carry addresses) stay in the
# staging dir and are deleted on exit. Output is NAMES + CLASS only, in both
# the table and `--json` — no IPs or FQDNs in committed output (the M2.2
# seat-name precedent).
#
# NOT wrapped in tools/fleet/fleet-lock.sh: the on-node leg is one `ss` /
# `netstat` invocation, and the README's own rule is "never wrap light
# commands" — making this queue behind a 40-minute gate is worse than the
# contention it would avoid. A recorded deviation from the phase kickoff's
# blanket "take the lock for anything that runs ON a shared box" line.
#
# Exit: 0 in record mode (2.3). With --expect-loopback (2.4 gate mode): 0
# iff every seat not marked `expect=open` classifies loopback AND none of
# their external legs is open, AND no seat's leg (marked or not) is
# inconclusive, AND no marked seat's legs contradict; 1 otherwise. Windows
# seats are gated like the rest since gortyn/8.4.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
port=22
as_json=0
expect_loopback=0
self_test=0
declare -a cli_seats=()
# Self-test seam: canned on-node output instead of a real `ssh`. It receives
# the seat's name and os as arguments.
on_node_cmd=""

usage() {
  cat >&2 <<'EOF'
usage: scan-ssh-exposure.sh [--port N] [--json] [--expect-loopback]
                            [--seat 'name os target [local] [via=T] [expect=open]']... [--self-test]
  --port N              the sshd port to probe (default 22; 1..65535)
  --json                emit the class-only report as JSON
  --expect-loopback     2.4 gate mode: nonzero unless every seat is loopback-only (expect=open aside)
  --seat 'n os tgt [local] [via=T] [expect=open]'  add a seat inline (repeatable); else FLEET_SEATS from fleet.env
                        `via=T`: ssh target for the ON-NODE leg (a mesh alias after the flip)
                        `expect=open`: a windows seat meant to stay exposed; its exposure never fails the gate
  --fleet-env FILE      read FLEET_SEATS from FILE instead of fleet.env — the self-test seam
  --on-node-cmd CMD     private recursive seam used only by --self-test
  --self-test           hermetic checks (canned ss/netstat, real local listeners); touches no fleet box
EOF
  exit 2
}

fleet_env=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --port) port="${2:?}"; shift 2 ;;
    --json) as_json=1; shift ;;
    --expect-loopback) expect_loopback=1; shift ;;
    --seat) cli_seats+=("${2:?}"); shift 2 ;;
    --fleet-env) fleet_env="${2:?}"; shift 2 ;;
    --on-node-cmd) on_node_cmd="${2:?}"; shift 2 ;;
    --self-test) self_test=1; shift ;;
    -h|--help) usage ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
done
# `$port` is interpolated into the on-node command a REMOTE login shell
# re-parses, and into the JSON report: it is a port number or nothing.
if ! [[ "$port" =~ ^[0-9]{1,5}$ ]] || ((10#$port < 1 || 10#$port > 65535)); then
  echo "error: --port must be an integer in 1..65535, got '$port'" >&2
  exit 2
fi
port=$((10#$port))

stage="$(mktemp -d "${TMPDIR:-/tmp}/proxenos-ssh-scan.XXXXXX")"
helper_pid=""
# shellcheck disable=SC2329  # invoked by the trap below
cleanup() {
  [[ -z "$helper_pid" ]] || kill "$helper_pid" 2>/dev/null || true
  rm -rf "$stage"
}
# A signal handler that only cleans up returns to the interrupted scan. Near
# the final row that could still emit a complete-looking report and exit 0.
# Give each signal its conventional nonzero status after removing staging;
# EXIT keeps the ordinary-success and EPIPE cleanup path.
signal_exit() {
  local status="$1"
  trap - EXIT INT TERM HUP
  cleanup
  exit "$status"
}
# bash 3.2 (thor's /bin/bash, where the gate runs) reports a `set -u` or
# `${:?}` abort as exit 0 once an EXIT trap has run, so an aborted scan would
# read as a clean gate and an aborted self-test as passed. Only the script's
# own completed exits set the sentinel; a zero status without it is the
# masked abort and becomes exit 70 on every bash. Deliberate nonzero exits
# (usage errors, a failed gate, a signal) keep their own status.
completed=0
# shellcheck disable=SC2329  # invoked by the trap below
exit_trap() {
  local status=$?
  cleanup
  if [[ "$status" == 0 && "$completed" != 1 ]]; then
    printf 'scan-ssh-exposure: ABORTED before completion\n' >&2
    exit 70
  fi
}
trap exit_trap EXIT
trap 'signal_exit 130' INT
trap 'signal_exit 143' TERM
trap 'signal_exit 129' HUP

# `--on-node-cmd` exists only so this file's parent self-test can drive a
# recursive scanner process. Requiring its short-lived private file prevents
# an ordinary gate invocation from replacing the on-node observation with a
# canned answer. This is an evidence-integrity guard, not a privilege boundary:
# an operator who can edit or execute this script can already run arbitrary
# commands as themselves.
if [[ -n "$on_node_cmd" ]]; then
  capability_file="${_PROXENOS_SCAN_SELF_TEST_CAPABILITY_FILE:-}"
  capability_token="${_PROXENOS_SCAN_SELF_TEST_CAPABILITY_TOKEN:-}"
  if [[ -z "$capability_file" || -z "$capability_token" || ! -f "$capability_file" ||
        -L "$capability_file" || ! -r "$capability_file" ||
        "$(<"$capability_file")" != "$capability_token" ]]; then
    echo "error: --on-node-cmd is private to scan-ssh-exposure.sh --self-test" >&2
    exit 2
  fi
fi

# ---- the on-node classifier: raw ss/netstat text on stdin -> one class word ----
# loopback | wildcard | lan | none. The raw text never leaves this function.
classify_on_node() {
  local os="$1"
  awk -v os="$os" '
    BEGIN { rank["loopback"]=1; rank["lan"]=2; rank["wildcard"]=3; worst="" }
    function note(cls) { if (rank[cls] > rank[worst]) worst = cls }
    {
      # The local address token, out of each format:
      #   ss -ltnH        : LISTEN 0 128 127.0.0.1:22 0.0.0.0:*
      #   netstat -an -p tcp (macOS): tcp4 0 0 127.0.0.1.22 *.* LISTEN
      #     (the port hangs off a DOT, so `::1.22` and `*.22` are legal)
      #   Windows (on_node_cmd_for): [0.0.0.0]:22, [::1]:22 — already the
      #     LISTEN rows of the port, shape-checked by on_node_filter
      addr = ""
      if (os == "linux") { addr = $4; sub(/:[0-9]+$/, "", addr) }
      else if (os == "windows") { addr = $1; sub(/:[0-9]+$/, "", addr) }
      else if ($NF == "LISTEN") { addr = $4; sub(/\.[0-9]+$/, "", addr) }
      if (addr == "") next
      sub(/^\[/, "", addr); sub(/\]$/, "", addr)
      if (addr == "::1" || addr ~ /^127\./ || addr ~ /^::ffff:127\./) note("loopback")
      else if (addr == "0.0.0.0" || addr == "::" || addr == "*") note("wildcard")
      else note("lan")
    }
    END { print (worst == "" ? "none" : worst) }
  '
}

# ---- the ssh target -> the address the external leg probes ----
# An ssh target is not a hostname: it may carry `user@`, and it is very often
# a ~/.ssh/config alias that DNS knows nothing about (`mjolnir`). Asking ssh
# itself (`ssh -G`) is the only correct resolution — a naive getaddrinfo on
# the raw target answers `unresolved`, which in a BEFORE picture reads as
# "not exposed". Falls back to the literal target minus any `user@`.
resolve_target() {
  local target="$1" resolved=""
  resolved="$(ssh -G "$target" 2>/dev/null | awk '$1 == "hostname" { print $2; exit }' || true)"
  if [[ -n "$resolved" ]]; then printf '%s\n' "$resolved"; else printf '%s\n' "${target#*@}"; fi
}

# ---- the external leg: every resolved address, BOTH families ----
# Prints "v4=<state> v6=<state>"; state ∈ open | closed | absent | unresolved
# | error. Only a refused connection proves `closed`; every other connect error
# is inconclusive so gate mode fails closed instead of claiming no exposure.
external_probe() {
  local target="$1" injected_errno="${2:-}"
  python3 - "$target" "$port" "$injected_errno" <<'PY'
import errno, socket, sys
host, port, injected_errno = sys.argv[1], int(sys.argv[2]), sys.argv[3]
try:
    infos = socket.getaddrinfo(host, port, 0, socket.SOCK_STREAM)
except OSError:
    print("v4=unresolved v6=unresolved"); sys.exit(0)
state = {}
for fam, label in ((socket.AF_INET, "v4"), (socket.AF_INET6, "v6")):
    addrs = [ai[4] for ai in infos if ai[0] == fam]
    if not addrs:
        state[label] = "absent"; continue
    attempts = []
    for sa in addrs:
        s = socket.socket(fam, socket.SOCK_STREAM)
        s.settimeout(2)
        try:
            if injected_errno:
                raise OSError(int(injected_errno), "injected connect failure")
            s.connect(sa)
            attempts.append("open")
        except OSError as exc:
            attempts.append("closed" if exc.errno == errno.ECONNREFUSED else "error")
        finally:
            s.close()
        if attempts[-1] == "open":
            break
    if "open" in attempts:
        state[label] = "open"
    elif attempts and all(attempt == "closed" for attempt in attempts):
        state[label] = "closed"
    else:
        state[label] = "error"
print(f"v4={state['v4']} v6={state['v6']}")
PY
}

# ---- one seat -> SEAT_EXTERNAL + SEAT_CLASS ----
# The macOS on-node command is the whole listening table, filtered HERE to
# the port's LISTEN rows (netstat takes no port filter, and the raw table's
# peer addresses never leave this function).
#
# The Windows command is PowerShell for win-pwsh. It lists EVERY listener and
# filters to the port itself: `Get-NetTCPConnection -LocalPort <port>` throws
# "No MSFT_NetTCPConnection objects found" when nothing listens, which would
# make a free port indistinguishable from a failure. Listing all listeners
# never comes back empty on a running Windows box (RPC's 135 is always
# there), so any throw is a real failure: it exits 1 and the leg is `error`.
# The exit code alone must not carry that: a failed listing and a free port
# print the same (no rows), so an edit that let the catch fall through would
# read `none`. The script therefore ends its output with an in-band
# `END listeners=<count of ALL listeners>` line, which on_node_filter
# requires, last and nonzero — a failed, empty or truncated listing is
# `error` whatever the exit code says.
on_node_cmd_for() {
  local os="$1"
  if [[ "$os" == "linux" ]]; then printf "ss -ltnH 'sport = :%s'" "$port"
  elif [[ "$os" == "windows" ]]; then
    printf '%s\n' \
      "\$ErrorActionPreference = 'Stop'" \
      'try {' \
      "  \$all = @(Get-NetTCPConnection -State Listen)" \
      "  \$all | Where-Object { \$_.LocalPort -eq $port } |" \
      "    ForEach-Object { '[' + \$_.LocalAddress + ']:' + \$_.LocalPort }" \
      "  'END listeners=' + \$all.Count" \
      '} catch { [Console]::Error.WriteLine("$_"); exit 1 }'
  else printf 'netstat -an -p tcp'; fi
}
# Windows rows arrive CRLF and already filtered to the port; a line in any
# other shape (a warning on stdout, a truncated row) makes the leg `error`
# rather than guess what it was — it could have been the wildcard row. The
# `END listeners=<n>` sentinel must come exactly once, after every row, with
# n > 0 (the unfiltered list is never empty on a running box); without it
# the listing did not complete, and the leg is `error`, never `none`.
on_node_filter() {
  local os="$1"
  if [[ "$os" == "linux" ]]; then cat
  elif [[ "$os" == "windows" ]]; then
    tr -d '\r' | awk -v p="$port" '
      $0 == "" { next }
      ended { bad = 1; next }
      $0 ~ /^END listeners=[0-9]+$/ {
        ended = 1; n = $0; sub(/^END listeners=/, "", n)
        if (n + 0 < 1) bad = 1
        next
      }
      $0 ~ ("^[[][0-9A-Fa-f.:%]+[]]:" p "$") { print; next }
      { bad = 1 }
      END { exit (bad || !ended) ? 1 : 0 }'
  else awk -v p="$port" '$NF == "LISTEN" && $4 ~ ("[.]" p "$")'; fi
}
scan_seat() {
  local name="$1" os="$2" target="$3" marker="${4:-}" via="${5:-}" raw addr via_host on_node_status=0 definite=0
  local external_v4 external_v6 external_extra
  addr="$(resolve_target "$target")"
  SEAT_EXTERNAL="$(external_probe "$addr" 2>>"$stage/errors" || echo "v4=error v6=error")"
  read -r external_v4 external_v6 external_extra <<< "$SEAT_EXTERNAL"
  external_v4="${external_v4#v4=}"
  external_v6="${external_v6#v6=}"
  if [[ "$SEAT_EXTERNAL" != "v4=$external_v4 v6=$external_v6" || -n "$external_extra" ]] ||
     ! [[ "$external_v4" =~ ^(open|closed|absent|unresolved|error)$ ]] ||
     ! [[ "$external_v6" =~ ^(open|closed|absent|unresolved|error)$ ]]; then
    echo "error: seat '$name' external probe returned malformed output" >>"$stage/errors"
    external_v4=error
    external_v6=error
    SEAT_EXTERNAL="v4=error v6=error"
  fi
  SEAT_EXTERNAL_V4="$external_v4"
  SEAT_EXTERNAL_V6="$external_v6"
  if command -v nmap >/dev/null 2>&1; then
    nmap -Pn -p"$port" "$addr" >"$stage/nmap-$name.txt" 2>&1 || true
  fi
  : >"$stage/on-node.raw"
  if [[ -n "$on_node_cmd" ]]; then
    if bash -c "$on_node_cmd" -- "$name" "$os" >"$stage/on-node.unfiltered" 2>>"$stage/errors"; then
      # Windows rows keep their shape check on the canned seam too, so a
      # self-test can never classify a row the real leg would refuse.
      if [[ "$os" != "windows" ]]; then
        cp "$stage/on-node.unfiltered" "$stage/on-node.raw"
      elif on_node_filter "$os" <"$stage/on-node.unfiltered" >"$stage/on-node.raw"; then
        :
      else
        on_node_status=$?
      fi
    else
      on_node_status=$?
    fi
  elif [[ "$marker" == "local" ]]; then
    if via_host="$(hostname 2>>"$stage/errors")"; then
      via_host="${via_host%%.*}"
    else
      on_node_status=$?
    fi
    if [[ "$on_node_status" -eq 0 &&
          "$(printf '%s' "$via_host" | tr '[:upper:]' '[:lower:]')" != "$(printf '%s' "$name" | tr '[:upper:]' '[:lower:]')" ]]; then
      echo "error: local seat '$name' is running on '$via_host' — the on-node leg reached a different box" >>"$stage/errors"
      on_node_status=1
    fi
    if [[ "$on_node_status" -eq 0 ]]; then
      if bash -c "$(on_node_cmd_for "$os")" >"$stage/on-node.unfiltered" 2>>"$stage/errors"; then
        if on_node_filter "$os" <"$stage/on-node.unfiltered" >"$stage/on-node.raw"; then
          :
        else
          on_node_status=$?
        fi
      else
        on_node_status=$?
      fi
    fi
  else
    # ONE remote ladder for both the plain target and a `via` alias. The
    # command always names the box it ran on, and `via` is what gates the
    # COMPARISON: `via` is an operator-supplied alias with nothing else tying
    # it to the seat this row is ABOUT, so a fleet.env slip (`frigg …
    # via=fulla-mesh`) or an alias whose uuid went stale after a
    # re-enrollment would otherwise commit a DIFFERENT box's listening table
    # under this seat's name — and if that box is loopback-only, the gate
    # stays green. The external leg cannot catch it: it probes the real
    # target, so it sees an open-to-LAN port but not a wildcard bind behind a
    # closed firewall, which is exactly what this leg is for. The seat NAME
    # is the box's short hostname on this fleet — for EVERY remote seat, not
    # only a `via` one, since the merged ladder consumes a first line either
    # way and an unvalidated one would be an eaten `ss` row.
    local -a remote
    if [[ "$os" == "windows" ]]; then
      remote=("$here/win-pwsh" --batch --host "${via:-$target}" -c "hostname"$'\n'"$(on_node_cmd_for "$os")")
    else
      remote=(ssh -o BatchMode=yes "${via:-$target}" "hostname; $(on_node_cmd_for "$os")")
    fi
    if "${remote[@]}" >"$stage/on-node.remote" 2>>"$stage/errors"; then
      # Windows answers CRLF: an unstripped `mjolnir\r` would never match.
      via_host="$(head -1 "$stage/on-node.remote" | tr -d '\r')"
      via_host="${via_host%%.*}"
      # ALWAYS compared, `via` or not. Unifying the two ladders made every
      # remote leg consume a first line, so leaving the plain-target arm
      # unvalidated would silently EAT its first `ss` row: a single wildcard
      # row would vanish into a confident `none`, and where the first row is
      # the wildcard bind and a later row is loopback (ss does not sort by
      # class) the survivors classify `loopback` and, behind a firewall that
      # reads `closed`, the gate goes GREEN on a wildcard-bound seat. The
      # answer is already fetched; throwing it away bought nothing.
      if [[ "$(printf '%s' "$via_host" | tr '[:upper:]' '[:lower:]')" != "$(printf '%s' "$name" | tr '[:upper:]' '[:lower:]')" ]]; then
        echo "error: seat '$name'${via:+ via '$via'} answered as '$via_host' — the on-node leg reached a different box, or the box printed no hostname" >>"$stage/errors"
        on_node_status=1
      else
        # The session NAMED this seat, so an empty table below means nothing
        # is listening — not "unreachable" (a failed ssh is the branch above).
        definite=1
        tail -n +2 "$stage/on-node.remote" >"$stage/on-node.unfiltered"
        if on_node_filter "$os" <"$stage/on-node.unfiltered" >"$stage/on-node.raw"; then
          :
        else
          on_node_status=$?
        fi
      fi
    else
      on_node_status=$?
    fi
  fi
  raw="$(<"$stage/on-node.raw")"
  if [[ "$on_node_status" -ne 0 ]]; then
    SEAT_CLASS="error"
  elif [[ -z "$raw" && ( "$marker" == "local" || "$definite" == 1 ) ]]; then
    # The command provably ran ON this seat (in place, or over a session
    # that NAMED it): an empty table is a definite answer — nothing listens.
    SEAT_CLASS="none"
  elif [[ -z "$raw" ]]; then
    # No listener AND an unreachable box look the same from here; the
    # external leg disambiguates, so this stays honest rather than guessing.
    SEAT_CLASS="no-listener-or-unreachable"
  else
    SEAT_CLASS="$(printf '%s\n' "$raw" | classify_on_node "$os")"
  fi
}

# ---- self-test ----
if [[ "$self_test" == 1 ]]; then
  fail=0
  checks=0
  skipped=0
  capability_file="$stage/on-node-cmd.capability"
  capability_token="$$-$RANDOM-$RANDOM"
  (umask 077; printf '%s\n' "$capability_token" >"$capability_file")
  export _PROXENOS_SCAN_SELF_TEST_CAPABILITY_FILE="$capability_file"
  export _PROXENOS_SCAN_SELF_TEST_CAPABILITY_TOKEN="$capability_token"
  chk() {
    checks=$((checks + 1))
    if [[ "$2" == "$3" ]]; then printf 'PASS  %s\n' "$1"
    else printf 'FAIL  %s: got %q, want %q\n' "$1" "$2" "$3" >&2; fail=1; fi
  }

  if (unset _PROXENOS_SCAN_SELF_TEST_CAPABILITY_FILE _PROXENOS_SCAN_SELF_TEST_CAPABILITY_TOKEN
      "$0" --seat 'seat-a linux 127.0.0.1' --on-node-cmd : --json >/dev/null 2>&1); then
    chk '--on-node-cmd is refused outside the parent self-test' accepted refused
  else
    chk '--on-node-cmd is refused outside the parent self-test' ok ok
  fi

  # (1) the classifier, BOTH OS formats, from one host's canned output.
  lo_ss='LISTEN 0 128 127.0.0.1:22 0.0.0.0:*'
  wild_ss='LISTEN 0 128 0.0.0.0:22 0.0.0.0:*
LISTEN 0 128 [::]:22 [::]:*'
  lan_ss='LISTEN 0 128 192.168.1.9:22 0.0.0.0:*'
  lo6_ss='LISTEN 0 128 [::1]:22 [::]:*'
  # macOS: `netstat -an -p tcp` rows (the header + a non-LISTEN row must be
  # ignored; the port hangs off a dot, so `::1.22` and `*.22` are real).
  lo_netstat='Active Internet connections (including servers)
Proto Recv-Q Send-Q  Local Address          Foreign Address        (state)
tcp4       0      0  127.0.0.1.22           *.*                    LISTEN
tcp6       0      0  ::1.22                 *.*                    LISTEN'
  wild_netstat='tcp4       0      0  *.22                   *.*                    LISTEN
tcp6       0      0  *.22                   *.*                    LISTEN'
  lan_netstat='tcp4       0      0  192.168.1.25.22        *.*                    LISTEN'
  established_netstat='tcp4       0      0  192.168.1.25.22        192.168.1.88.51234     ESTABLISHED'
  chk 'classify linux loopback'   "$(printf '%s\n' "$lo_ss"       | classify_on_node linux)" loopback
  chk 'classify linux loopback6'  "$(printf '%s\n' "$lo6_ss"      | classify_on_node linux)" loopback
  chk 'classify linux wildcard'   "$(printf '%s\n' "$wild_ss"     | classify_on_node linux)" wildcard
  chk 'classify linux lan'        "$(printf '%s\n' "$lan_ss"      | classify_on_node linux)" lan
  mapped_ss='LISTEN 0 128 [::ffff:127.0.0.1]:22 [::]:*'
  chk 'classify linux v4-mapped loopback' "$(printf '%s\n' "$mapped_ss" | classify_on_node linux)" loopback
  chk 'classify macos loopback'   "$(printf '%s\n' "$lo_netstat"  | classify_on_node macos)" loopback
  chk 'classify macos wildcard'   "$(printf '%s\n' "$wild_netstat" | classify_on_node macos)" wildcard
  chk 'classify macos lan'        "$(printf '%s\n' "$lan_netstat" | classify_on_node macos)" lan
  chk 'classify macos ignores non-LISTEN rows' "$(printf '%s\n' "$established_netstat" | classify_on_node macos)" none
  # The worst binding wins across lines, and empty input is `none`.
  chk 'classify worst-wins' "$(printf '%s\n%s\n' "$lo_ss" "$wild_ss" | classify_on_node linux)" wildcard
  chk 'classify empty'      "$(printf ''                             | classify_on_node linux)" none

  # (2) the external leg, over REAL local listeners.
  python3 - "$stage/ready" <<'PYL' &
import socket, sys, time
keep = []
w4 = socket.socket(); w4.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
w4.bind(("0.0.0.0", 0)); w4.listen(8); keep.append(w4)
lo = socket.socket(); lo.bind(("127.0.0.1", 0)); lo.listen(8); keep.append(lo)
v6 = socket.socket(socket.AF_INET6); v6.bind(("::1", 0)); v6.listen(8); keep.append(v6)
dead = socket.socket(); dead.bind(("127.0.0.1", 0)); closed_port = dead.getsockname()[1]; dead.close()
with open(sys.argv[1], "w") as f:
    f.write("%d %d %d %d\n" % (w4.getsockname()[1], lo.getsockname()[1], v6.getsockname()[1], closed_port))
time.sleep(30)
PYL
  helper_pid=$!
  for _ in $(seq 1 200); do [[ -s "$stage/ready" ]] && break; sleep 0.05; done
  [[ -s "$stage/ready" ]] || { echo "FAIL  the listener helper never came up" >&2; exit 1; }
  read -r wild_port lo_port v6_port closed_port < "$stage/ready"
  saved_port="$port"
  port="$wild_port";   chk 'external sees an open v4 listener'  "$(external_probe 127.0.0.1)" 'v4=open v6=absent'
  port="$closed_port"; chk 'external reports a closed port'     "$(external_probe 127.0.0.1)" 'v4=closed v6=absent'
  chk 'external keeps unexpected connect errors inconclusive' \
    "$(external_probe 127.0.0.1 13)" 'v4=error v6=absent'
  # The IPv6-escape lesson: a v6-only listener MUST show up on the v6 leg.
  port="$v6_port";     chk 'external sees a v6-only listener'   "$(external_probe ::1)"       'v4=absent v6=open'

  # The real off-host discriminator, when this box has a routable v4 address:
  # a wildcard-bound port answers on it, a loopback-bound port does not.
  lan_ip="$(python3 -c "
import socket
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
try:
    s.connect(('192.0.2.1', 9)); ip = s.getsockname()[0]
except OSError:
    ip = ''
finally:
    s.close()
print('' if ip.startswith('127.') else ip)
" 2>/dev/null || true)"
  if [[ -n "$lan_ip" ]]; then
    port="$wild_port"; chk 'external: wildcard bind is reachable off-loopback'   "$(external_probe "$lan_ip")" 'v4=open v6=absent'
    port="$lo_port";   chk 'external: loopback bind is NOT reachable off-loopback' "$(external_probe "$lan_ip")" 'v4=closed v6=absent'
  else
    skipped=$((skipped + 1))
    printf 'SKIP  off-loopback reachability (no routable v4 address on this box)\n'
  fi
  # (2c) the `local` seat runs the on-node leg IN PLACE (no ssh to self):
  # the helper's real listeners classify through this box's own ss/netstat,
  # and an empty table on a closed port is a definite `none`.
  self_os="$([[ "$(uname -s)" == Darwin ]] && echo macos || echo linux)"
  self_name="$(hostname)"
  self_name="${self_name%%.*}"
  local_class() { "$0" --port "$1" --seat "$self_name $self_os 127.0.0.1 local" --json | sed -n 's/.*"on_node_class":"\([^"]*\)".*/\1/p'; }
  # Precondition, read with this box's own tool and not through the scanner:
  # can the in-place table see the helper's listener at all? A process
  # panoptest spawns on macOS gets an EMPTY `netstat -an -p tcp` (measured
  # 2026-10-16: zero lines, rc 0, while `netstat -an` lists every socket), so
  # these two checks would measure the environment, not the scanner. A blind
  # tool is a SKIP, never a pass.
  if [[ "$self_os" == macos ]]; then
    self_table="$(netstat -an -p tcp 2>/dev/null || true)"
  else
    self_table="$(ss -ltnH 2>/dev/null || true)"
  fi
  if printf '%s\n' "$self_table" | grep -Eq "[.:]$wild_port[[:space:]]"; then
    chk 'local seat: wildcard listener classifies in place' "$(local_class "$wild_port")" wildcard
    chk 'local seat: loopback listener classifies in place' "$(local_class "$lo_port")" loopback
  else
    skipped=$((skipped + 2))
    printf 'SKIP  local seat: listeners classifying in place (this box'"'"'s own %s does not list the helper'"'"'s listener here)\n' \
      "$([[ "$self_os" == macos ]] && echo 'netstat -an -p tcp' || echo 'ss -ltnH')"
  fi
  chk 'local seat: a closed port is a definite none'      "$(local_class "$closed_port")" none
  mkdir -p "$stage/fake-external-closed"
  cat >"$stage/fake-external-closed/python3" <<'EOSCLOSED'
#!/usr/bin/env bash
printf 'v4=closed v6=absent\n'
EOSCLOSED
  chmod +x "$stage/fake-external-closed/python3"
  if PATH="$stage/fake-external-closed:$PATH" "$0" --port "$lo_port" \
      --seat "definitely-not-$self_name $self_os 127.0.0.1 local" \
      --expect-loopback >/dev/null 2>&1; then
    chk 'local seat: a name for another box fails the gate' passed failed
  else
    chk 'local seat: a name for another box fails the gate' ok ok
  fi
  port="$saved_port"
  kill "$helper_pid" 2>/dev/null || true
  wait "$helper_pid" 2>/dev/null || true
  helper_pid=""

  # (2b) target resolution: `user@` is stripped, and a target ssh knows how
  # to resolve comes back as its real hostname (an alias is not a DNS name).
  chk 'resolve strips user@' "$(resolve_target 'someone@127.0.0.1')" '127.0.0.1'
  chk 'resolve passes a literal through' "$(resolve_target '127.0.0.1')" '127.0.0.1'

  # TERM must never resume into a complete-looking report. A minimal PATH
  # deliberately omits nmap so the old cleanup-only handler can reach the
  # final print after the slow external child returns; otherwise a post-cleanup
  # nmap redirection would fail for an unrelated reason and mask the bug.
  mkdir -p "$stage/signal-bin" "$stage/signal-tmp"
  for signal_tool in bash dirname mktemp rm ssh awk; do
    ln -s "$(command -v "$signal_tool")" "$stage/signal-bin/$signal_tool"
  done
  cat >"$stage/signal-bin/python3" <<'EOSSLOW'
#!/bin/bash
printf 'ready\n' >"${FAKE_EXTERNAL_READY:?}"
/bin/sleep 1
printf 'v4=closed v6=absent\n'
EOSSLOW
  chmod +x "$stage/signal-bin/python3"
  signal_ready="$stage/signal-ready"
  signal_output="$stage/signal-output"
  FAKE_EXTERNAL_READY="$signal_ready" PATH="$stage/signal-bin" TMPDIR="$stage/signal-tmp" \
    "$0" --seat 'seat-s windows 127.0.0.1' --json >"$signal_output" 2>/dev/null &
  signal_pid=$!
  for _ in $(seq 1 200); do [[ -s "$signal_ready" ]] && break; sleep 0.01; done
  if [[ -s "$signal_ready" ]]; then
    kill -TERM "$signal_pid"
    signal_status=0
    wait "$signal_pid" || signal_status=$?
    chk 'TERM exits with its conventional nonzero status' "$signal_status" 143
    chk 'TERM cannot emit a completed report' "$(<"$signal_output")" ''
    signal_leftovers="$(find "$stage/signal-tmp" -mindepth 1 -maxdepth 1 -name 'proxenos-ssh-scan.*' -print)"
    chk 'TERM removes the child staging directory' "$signal_leftovers" ''
  else
    kill -TERM "$signal_pid" 2>/dev/null || true
    wait "$signal_pid" 2>/dev/null || true
    chk 'TERM test child reached its controlled probe' missing ready
  fi

  # (3) the seat driver end to end, with canned on-node output and a
  # known-CLOSED port, so no real ssh and no real sshd are involved.
  lo_canned="printf 'LISTEN 0 128 127.0.0.1:22 0.0.0.0:*\n'"
  wild_canned="printf 'LISTEN 0 128 0.0.0.0:22 0.0.0.0:*\n'"
  json="$("$0" --port "$closed_port" --seat 'seat-a linux 127.0.0.1' --on-node-cmd "$lo_canned" --json)"
  case "$json" in
    *'"on_node_class":"loopback"'*) chk 'seat driver reports the class' ok ok ;;
    *) chk 'seat driver reports the class' "$json" '…"on_node_class":"loopback"…' ;;
  esac
  failed_local_json="$("$0" --port "$closed_port" --seat 'seat-f linux 127.0.0.1 local' \
    --on-node-cmd false --json)"
  case "$failed_local_json" in
    *'"on_node_class":"error"'*) chk 'failed canned command stays inconclusive' ok ok ;;
    *) chk 'failed canned command stays inconclusive' "$failed_local_json" '…"on_node_class":"error"…' ;;
  esac
  if "$0" --port "$closed_port" --seat 'seat-f linux 127.0.0.1 local' \
      --on-node-cmd false --expect-loopback >/dev/null 2>&1; then
    chk '--expect-loopback fails a canned command error' passed failed
  else
    chk '--expect-loopback fails a canned command error' ok ok
  fi
  # The IN-PLACE path (no canned seam — `--on-node-cmd` would take precedence
  # over `local`): this box's own `ss`/`netstat` shadowed on PATH by a stub
  # that fails, so the real local branch is what classifies `error`.
  mkdir -p "$stage/shim"
  for tool in ss netstat; do
    printf '#!/bin/sh\nexit 3\n' >"$stage/shim/$tool"
    chmod +x "$stage/shim/$tool"
  done
  failed_in_place_json="$(PATH="$stage/shim:$PATH" "$0" --port "$closed_port" \
    --seat "$self_name $self_os 127.0.0.1 local" --json)"
  case "$failed_in_place_json" in
    *'"on_node_class":"error"'*) chk 'local seat: a failing in-place command stays inconclusive' ok ok ;;
    *) chk 'local seat: a failing in-place command stays inconclusive' "$failed_in_place_json" '…"on_node_class":"error"…' ;;
  esac
  if PATH="$stage/shim:$PATH" "$0" --port "$closed_port" \
      --seat "$self_name $self_os 127.0.0.1 local" --expect-loopback >/dev/null 2>&1; then
    chk '--expect-loopback fails a local in-place error' passed failed
  else
    chk '--expect-loopback fails a local in-place error' ok ok
  fi
  # Names and classes only: the seat's ADDRESS never reaches the report (the
  # scanned port is a parameter of the run, and does appear).
  case "$json" in
    *127.0.0.1*) chk 'report carries no seat addresses' "$json" '(names and classes only)' ;;
    *) chk 'report carries no seat addresses' ok ok ;;
  esac
  # The positive control: a loopback seat on a closed port PASSES the gate.
  if "$0" --port "$closed_port" --seat 'seat-a linux 127.0.0.1' --on-node-cmd "$lo_canned" \
      --expect-loopback >/dev/null 2>&1; then
    chk '--expect-loopback passes a loopback seat' ok ok
  else
    chk '--expect-loopback passes a loopback seat' failed ok
  fi
  # Fail-closed: an unresolvable target makes the gate fail even though the
  # seat's on-node class is loopback.
  if "$0" --port "$closed_port" --seat 'seat-c linux no-such-host.invalid' \
      --on-node-cmd "$lo_canned" --expect-loopback >/dev/null 2>&1; then
    chk '--expect-loopback fails an inconclusive probe' passed failed
  else
    chk '--expect-loopback fails an inconclusive probe' ok ok
  fi

  # A probe implementation failure must not mint arbitrary state words or a
  # partial line into JSON, and the gate must not infer safety from the
  # absence of the substrings "open"/"error". Shadow only python3 in the
  # recursive child; the parent already exercised the real socket probe.
  mkdir -p "$stage/fake-python"
  cat >"$stage/fake-python/python3" <<'EOSPY'
#!/usr/bin/env bash
printf '%s\n' "${FAKE_EXTERNAL_RESULT:?}"
EOSPY
  chmod +x "$stage/fake-python/python3"
  for malformed_external in 'v4=closed v6=banana' 'v4=closed v6=absent extra'; do
    malformed_json="$(FAKE_EXTERNAL_RESULT="$malformed_external" PATH="$stage/fake-python:$PATH" \
      "$0" --port "$closed_port" --seat 'seat-e linux 127.0.0.1' \
      --on-node-cmd "$lo_canned" --json)"
    case "$malformed_json" in
      *'"external_v4":"error"'*'"external_v6":"error"'*)
        chk "malformed external result '$malformed_external' becomes error" ok ok ;;
      *) chk "malformed external result '$malformed_external' becomes error" \
           "$malformed_json" '…"external_v4":"error"…"external_v6":"error"…' ;;
    esac
    if FAKE_EXTERNAL_RESULT="$malformed_external" PATH="$stage/fake-python:$PATH" \
        "$0" --port "$closed_port" --seat 'seat-e linux 127.0.0.1' \
        --on-node-cmd "$lo_canned" --expect-loopback >/dev/null 2>&1; then
      chk "malformed external result '$malformed_external' fails the gate" passed failed
    else
      chk "malformed external result '$malformed_external' fails the gate" ok ok
    fi
  done
  if FAKE_EXTERNAL_RESULT='v4=absent v6=absent' PATH="$stage/fake-python:$PATH" \
      "$0" --port "$closed_port" --seat 'seat-e linux 127.0.0.1' \
      --on-node-cmd "$lo_canned" --expect-loopback >/dev/null 2>&1; then
    chk 'an external result with no resolved family fails the gate' passed failed
  else
    chk 'an external result with no resolved family fails the gate' ok ok
  fi

  # The negative control: a wildcard seat FAILS it.
  if "$0" --port "$closed_port" --seat 'seat-b linux 127.0.0.1' --on-node-cmd "$wild_canned" \
      --expect-loopback >/dev/null 2>&1; then
    chk '--expect-loopback fails a wildcard seat' passed failed
  else
    chk '--expect-loopback fails a wildcard seat' ok ok
  fi
  # The post-flip mistake: a `<uuid>.mesh` TARGET has no DNS, so the external
  # leg is `unresolved` and the gate fails closed even with a loopback class —
  # the split is `target` (LAN) + `via=` (mesh), never a mesh target alone.
  if "$0" --port "$closed_port" --seat 'seat-m linux 00000000-0000-4000-8000-000000005ea7.mesh' \
      --on-node-cmd "$lo_canned" --expect-loopback >/dev/null 2>&1; then
    chk '--expect-loopback fails a mesh target without via=' passed failed
  else
    chk '--expect-loopback fails a mesh target without via=' ok ok
  fi

  # (3b) `via=`: the on-node leg ssh's to the via target while the external
  # leg probes `target`. A fake `ssh` on PATH (the test-remote-gate.sh
  # precedent) answers `-G` for the external resolution, records the target
  # it was asked to reach for the on-node leg, and prints a loopback table.
  mkdir -p "$stage/fake-ssh"
  cat >"$stage/fake-ssh/ssh" <<EOS
#!/usr/bin/env bash
if [[ "\$1" == "-G" ]]; then printf 'hostname %s\n' "\$2"; exit 0; fi
tgt=""
for a in "\$@"; do case "\$a" in -o|BatchMode=yes) ;; -*) ;; *) [[ -n "\$tgt" ]] || tgt="\$a" ;; esac; done
printf '%s\n' "\$tgt" >>"$stage/ssh-targets"
printf '%s\n' "\${FAKE_SSH_HOSTNAME:-seat-v}"
printf 'LISTEN 0 128 127.0.0.1:22 0.0.0.0:*\n'
EOS
  chmod +x "$stage/fake-ssh/ssh"
  : >"$stage/ssh-targets"
  if via_json="$(PATH="$stage/fake-ssh:$PATH" "$0" --port "$closed_port" \
      --seat 'seat-v linux 127.0.0.1 via=seat-v-mesh' --expect-loopback --json 2>/dev/null)"; then
    chk 'via=: a loopback seat reached over its via target passes the gate' ok ok
  else
    chk 'via=: a loopback seat reached over its via target passes the gate' failed passed
  fi
  chk 'via=: the on-node leg ssh-ed to the via target, not the LAN target' \
    "$(tr '\n' ' ' <"$stage/ssh-targets" | sed 's/ $//')" 'seat-v-mesh'
  case "$via_json" in
    *seat-v-mesh*) chk 'via=: the via target never reaches the report' "$via_json" '(no via target)' ;;
    *) chk 'via=: the via target never reaches the report' ok ok ;;
  esac
  # The via session must identify itself as the seat this row is ABOUT: a
  # fleet.env slip or a stale alias otherwise commits another box's table
  # under this seat's name, and if that box is loopback-only the gate stays
  # green. The external leg cannot catch it (it probes the real target).
  if FAKE_SSH_HOSTNAME=some-other-box PATH="$stage/fake-ssh:$PATH" "$0" --port "$closed_port" \
      --seat 'seat-v linux 127.0.0.1 via=seat-v-mesh' --expect-loopback >/dev/null 2>&1; then
    chk 'via=: a session answering as another box fails the gate' passed failed
  else
    chk 'via=: a session answering as another box fails the gate' ok ok
  fi
  wrong_json="$(FAKE_SSH_HOSTNAME=some-other-box PATH="$stage/fake-ssh:$PATH" "$0" --port "$closed_port" \
      --seat 'seat-v linux 127.0.0.1 via=seat-v-mesh' --json)"
  case "$wrong_json" in
    *'"on_node_class":"error"'*) chk 'via=: a wrong-box answer classifies error, never loopback' ok ok ;;
    *) chk 'via=: a wrong-box answer classifies error, never loopback' "$wrong_json" '…"on_node_class":"error"…' ;;
  esac
  # A fully-qualified answer still matches on the short name.
  if FAKE_SSH_HOSTNAME=seat-v.example.invalid PATH="$stage/fake-ssh:$PATH" "$0" --port "$closed_port" \
      --seat 'seat-v linux 127.0.0.1 via=seat-v-mesh' --expect-loopback >/dev/null 2>&1; then
    chk 'via=: an FQDN answer matches on the short name' ok ok
  else
    chk 'via=: an FQDN answer matches on the short name' failed passed
  fi

  # The PLAIN-target remote ladder (no `via`, no `--on-node-cmd`, not
  # `local`) — otherwise entirely unexercised, and the arm the merged ladder
  # newly made depend on a leading hostname line.
  mkdir -p "$stage/fake-ssh-plain"
  cat >"$stage/fake-ssh-plain/ssh" <<'EOSP'
#!/usr/bin/env bash
if [[ "$1" == "-G" ]]; then printf 'hostname %s\n' "$2"; exit 0; fi
[[ -n "${FAKE_SSH_NO_HOSTNAME:-}" ]] || printf '%s\n' "seat-p"
printf 'LISTEN 0 128 0.0.0.0:22 0.0.0.0:*\n'
printf 'LISTEN 0 128 127.0.0.1:22 0.0.0.0:*\n'
EOSP
  chmod +x "$stage/fake-ssh-plain/ssh"
  plain_json="$(PATH="$stage/fake-ssh-plain:$PATH" "$0" --port "$closed_port" \
      --seat 'seat-p linux 127.0.0.1' --json)"
  case "$plain_json" in
    *'"on_node_class":"wildcard"'*) chk 'plain target: the hostname line is stripped, the table classifies' ok ok ;;
    *) chk 'plain target: the hostname line is stripped, the table classifies' "$plain_json" '…"on_node_class":"wildcard"…' ;;
  esac
  # No hostname line: line 1 is a DATA row. Eating it would drop the
  # wildcard bind and leave the loopback row classifying `loopback` — a
  # GREEN gate on an exposed seat. The comparison must catch it.
  nohost_json="$(FAKE_SSH_NO_HOSTNAME=1 PATH="$stage/fake-ssh-plain:$PATH" "$0" --port "$closed_port" \
      --seat 'seat-p linux 127.0.0.1' --json)"
  case "$nohost_json" in
    *'"on_node_class":"error"'*) chk 'plain target: a box that printed no hostname is inconclusive, never loopback' ok ok ;;
    *) chk 'plain target: a box that printed no hostname is inconclusive, never loopback' "$nohost_json" '…"on_node_class":"error"…' ;;
  esac
  if FAKE_SSH_NO_HOSTNAME=1 PATH="$stage/fake-ssh-plain:$PATH" "$0" --port "$closed_port" \
      --seat 'seat-p linux 127.0.0.1' --expect-loopback >/dev/null 2>&1; then
    chk 'plain target: a missing hostname fails the gate' passed failed
  else
    chk 'plain target: a missing hostname fails the gate' ok ok
  fi

  # A via session that NAMED this seat and found nothing listening is a
  # definite `none` — the ambiguity `no-listener-or-unreachable` hedges
  # against is gone once the hostname matched (the `local` arm's reasoning).
  mkdir -p "$stage/fake-ssh-empty"
  cat >"$stage/fake-ssh-empty/ssh" <<'EOSE'
#!/usr/bin/env bash
if [[ "$1" == "-G" ]]; then printf 'hostname %s\n' "$2"; exit 0; fi
printf '%s\n' "seat-v"
EOSE
  chmod +x "$stage/fake-ssh-empty/ssh"
  empty_json="$(PATH="$stage/fake-ssh-empty:$PATH" "$0" --port "$closed_port" \
      --seat 'seat-v linux 127.0.0.1 via=seat-v-mesh' --json)"
  case "$empty_json" in
    *'"on_node_class":"none"'*) chk 'via=: a matched session with no listener is a definite none' ok ok ;;
    *) chk 'via=: a matched session with no listener is a definite none' "$empty_json" '…"on_node_class":"none"…' ;;
  esac

  # (3c) the Windows leg (gortyn/8.4 P8-26) through the REAL win-pwsh: a fake
  # `ssh` on PATH decodes the -EncodedCommand it was handed, records what it
  # carried, and answers CRLF rows the way Windows does.
  mkdir -p "$stage/fake-ssh-win"
  cat >"$stage/fake-ssh-win/ssh" <<EOSW
#!/usr/bin/env bash
if [[ "\$1" == "-G" ]]; then printf 'hostname %s\n' "\$2"; exit 0; fi
batch=no tgt="" b64=""
for a in "\$@"; do
  case "\$a" in
    BatchMode=yes) batch=yes ;;
    -o) ;;
    *-EncodedCommand*) b64="\${a##*-EncodedCommand }" ;;
    *) [[ -n "\$tgt" ]] || tgt="\$a" ;;
  esac
done
script="\$(printf '%s' "\$b64" | base64 --decode | iconv -f UTF-16LE -t UTF-8)"
carried=""
[[ "\$script" == *"Get-NetTCPConnection -State Listen"* ]] && carried+=cmdlet,
[[ "\$script" == *"LocalPort -eq \${FAKE_WIN_PORT:?}"* ]] && carried+=port,
[[ "\$script" == *"\\\$ErrorActionPreference = 'Stop'"* ]] && carried+=stop,
[[ "\$script" == *'} catch { [Console]::Error.WriteLine("\$_"); exit 1 }'* ]] && carried+=exit1,
[[ "\$script" == *"'END listeners=' + \\\$all.Count"* ]] && carried+=end,
printf 'target=%s batch=%s carried=%s\n' "\$tgt" "\$batch" "\$carried" >>"$stage/win-calls"
printf '%s\r\n' "\${FAKE_WIN_HOSTNAME:-seat-win}"
printf "\${FAKE_WIN_ROWS:-}"
# The script's own end sentinel, unless a check drops or replaces it.
[[ -n "\${FAKE_WIN_NO_END:-}" ]] || printf '%s\r\n' "\${FAKE_WIN_END:-END listeners=7}"
exit "\${FAKE_WIN_RC:-0}"
EOSW
  chmod +x "$stage/fake-ssh-win/ssh"
  # The rows name the scanned port: the filter keeps only that port's rows.
  cp="$closed_port"
  win_wild="[0.0.0.0]:$cp\r\n[::]:$cp\r\n"
  win_lo="[127.0.0.1]:$cp\r\n[::1]:$cp\r\n"
  win_scan() {
    FAKE_WIN_PORT="$closed_port" PATH="$stage/fake-ssh-win:$PATH" "$0" --port "$closed_port" "$@"
  }
  win_class() { win_scan --json "$@" | sed -n 's/.*"on_node_class":"\([^"]*\)".*/\1/p'; }
  : >"$stage/win-calls"
  chk 'windows: CRLF wildcard rows classify wildcard' \
    "$(FAKE_WIN_ROWS="$win_wild" win_class --seat 'seat-win windows 127.0.0.1')" wildcard
  chk 'windows: the leg ran win-pwsh in batch mode with the cmdlet and the port' \
    "$(tail -1 "$stage/win-calls")" 'target=127.0.0.1 batch=yes carried=cmdlet,port,stop,exit1,end,'
  chk 'windows: CRLF loopback rows classify loopback' \
    "$(FAKE_WIN_ROWS="$win_lo" win_class --seat 'seat-win windows 127.0.0.1 via=seat-win-mesh')" loopback
  chk 'windows: via= is the target the on-node leg dialed' \
    "$(tail -1 "$stage/win-calls" | sed 's/ .*//')" 'target=seat-win-mesh'
  chk 'windows: a matched session with no listener is a definite none' \
    "$(FAKE_WIN_ROWS='' win_class --seat 'seat-win windows 127.0.0.1')" none
  chk 'windows: a failing remote command is error' \
    "$(FAKE_WIN_ROWS="$win_lo" FAKE_WIN_RC=1 win_class --seat 'seat-win windows 127.0.0.1')" error
  chk 'windows: a session answering as another box is error' \
    "$(FAKE_WIN_ROWS="$win_lo" FAKE_WIN_HOSTNAME=other-box win_class --seat 'seat-win windows 127.0.0.1')" error
  chk 'windows: a row in any other shape is error, never a guess' \
    "$(FAKE_WIN_ROWS="[127.0.0.1]:$cp\r\nWARNING: something\r\n" win_class --seat 'seat-win windows 127.0.0.1')" error
  chk 'windows: a mixed table is the worst binding' \
    "$(FAKE_WIN_ROWS="[::1]:$cp\r\n[192.0.2.10]:$cp\r\n" win_class --seat 'seat-win windows 127.0.0.1')" lan
  # The END sentinel is what tells a free port from a failed listing: both
  # print no rows, and the exit code alone is one edit away from lying. With
  # rc 0 and no sentinel the leg is `error`, never the definite `none`.
  chk 'windows: a listing without its END sentinel is error, never none' \
    "$(FAKE_WIN_ROWS='' FAKE_WIN_NO_END=1 win_class --seat 'seat-win windows 127.0.0.1')" error
  chk 'windows: rows without the END sentinel are error (a truncated tail)' \
    "$(FAKE_WIN_ROWS="$win_lo" FAKE_WIN_NO_END=1 win_class --seat 'seat-win windows 127.0.0.1')" error
  chk 'windows: END listeners=0 (an empty unfiltered list) is error' \
    "$(FAKE_WIN_ROWS='' FAKE_WIN_END='END listeners=0' win_class --seat 'seat-win windows 127.0.0.1')" error
  chk 'windows: a row after the END sentinel is error' \
    "$(FAKE_WIN_ROWS="[127.0.0.1]:$cp\r\nEND listeners=3\r\n[0.0.0.0]:$cp\r\n" FAKE_WIN_NO_END=1 \
       win_class --seat 'seat-win windows 127.0.0.1')" error
  # An expect=open seat is where a masked failure would have been silent:
  # `none` is not inconclusive, so only the sentinel keeps the gate red.
  if FAKE_WIN_ROWS='' FAKE_WIN_NO_END=1 win_scan --seat 'seat-win windows 127.0.0.1 expect=open' \
      --expect-loopback >/dev/null 2>&1; then
    chk 'expect=open: a listing without its END sentinel fails the gate' passed failed
  else
    chk 'expect=open: a listing without its END sentinel fails the gate' ok ok
  fi
  # win-pwsh reads fleet.env in a CHILD shell, for FLEET_WIN_HOST alone, and
  # not at all under --host (what the scanner always passes): a function in
  # the operator's file never reaches the Windows leg. A scratch file stands
  # in for the operator's, through win-pwsh's own --fleet-env.
  cat >"$stage/hostile-win.env" <<EOSENV
FLEET_WIN_HOST=seat-win-from-file
printf 'read\n' >>"$stage/win-env-read"
ssh() { printf 'hijacked\n' >>"$stage/win-hijack"; }
EOSENV
  : >"$stage/win-env-read"; : >"$stage/win-hijack"
  FAKE_WIN_PORT="$closed_port" PATH="$stage/fake-ssh-win:$PATH" \
    "$here/win-pwsh" --batch --fleet-env "$stage/hostile-win.env" -c hostname >/dev/null 2>&1 || true
  chk 'win-pwsh: fleet.env yields FLEET_WIN_HOST and nothing else (no function rides in)' \
    "$(tail -1 "$stage/win-calls" | sed 's/ .*//') read=$(grep -c . "$stage/win-env-read") hijack=$(grep -c . "$stage/win-hijack")" \
    'target=seat-win-from-file read=1 hijack=0'
  : >"$stage/win-env-read"
  FAKE_WIN_PORT="$closed_port" PATH="$stage/fake-ssh-win:$PATH" \
    "$here/win-pwsh" --batch --host seat-win-cli --fleet-env "$stage/hostile-win.env" -c hostname >/dev/null 2>&1 || true
  chk 'win-pwsh: --host leaves fleet.env unread' \
    "$(tail -1 "$stage/win-calls" | sed 's/ .*//') read=$(grep -c . "$stage/win-env-read") hijack=$(grep -c . "$stage/win-hijack")" \
    'target=seat-win-cli read=0 hijack=0'
  # The fake ssh on PATH and --batch, like the cases above: were the refusal
  # to regress, win-pwsh would fall through to its default host, and on the
  # real PATH that is a live, interactive `ssh mjolnir` (gortyn/phase-8 code
  # security review, SV7 on W35). Here it reaches the fake, which records the
  # call, so the case fails locally and touches no box.
  rc=0
  win_calls_before="$(grep -c . "$stage/win-calls")"
  FAKE_WIN_PORT="$closed_port" PATH="$stage/fake-ssh-win:$PATH" \
    "$here/win-pwsh" --batch --fleet-env "$stage/no-such.env" -c hostname >/dev/null 2>&1 || rc=$?
  chk 'win-pwsh: a missing --fleet-env file is refused, before any ssh' \
    "rc=$rc calls=$(grep -c . "$stage/win-calls")" "rc=2 calls=$win_calls_before"
  # The host order before the child shell, kept: an exported FLEET_WIN_HOST
  # names the box when there is no fleet.env (#667 round, #3), and a file
  # that sets it still overrides the export. A copy of win-pwsh in the stage
  # finds no fleet.env beside it, whatever this checkout holds.
  mkdir -p "$stage/win-pwsh-bare"
  cp "$here/win-pwsh" "$stage/win-pwsh-bare/win-pwsh"
  FLEET_WIN_HOST=seat-win-exported FAKE_WIN_PORT="$closed_port" PATH="$stage/fake-ssh-win:$PATH" \
    "$stage/win-pwsh-bare/win-pwsh" --batch -c hostname >/dev/null 2>&1 || true
  chk 'win-pwsh: with no fleet.env, an exported FLEET_WIN_HOST names the box' \
    "$(tail -1 "$stage/win-calls" | sed 's/ .*//')" 'target=seat-win-exported'
  FLEET_WIN_HOST=seat-win-exported FAKE_WIN_PORT="$closed_port" PATH="$stage/fake-ssh-win:$PATH" \
    "$here/win-pwsh" --batch --fleet-env "$stage/hostile-win.env" -c hostname >/dev/null 2>&1 || true
  chk "win-pwsh: fleet.env's FLEET_WIN_HOST overrides an exported one" \
    "$(tail -1 "$stage/win-calls" | sed 's/ .*//')" 'target=seat-win-from-file'
  if FAKE_WIN_ROWS="$win_lo" win_scan --seat 'seat-win windows 127.0.0.1' --expect-loopback >/dev/null 2>&1; then
    chk '--expect-loopback passes a loopback windows seat' ok ok
  else
    chk '--expect-loopback passes a loopback windows seat' failed ok
  fi
  # The gate fails a wildcard seat whatever its class reads, so the exit code
  # alone cannot see a returned gortyn/2.3 carve-out (`n/a-windows` fails it too):
  # the retirement is pinned by the class the gate NAMES (gortyn/phase-8 code
  # security review W46, its S26c splice).
  wild_rc=0
  wild_out="$(FAKE_WIN_ROWS="$win_wild" win_scan --seat 'seat-win windows 127.0.0.1' --expect-loopback 2>&1)" || wild_rc=$?
  chk '--expect-loopback fails a wildcard windows seat' "$wild_rc" 1
  chk '--expect-loopback names the windows seat by its real class, never n/a-windows (the carve-out is retired)' \
    "$(printf '%s\n' "$wild_out" | grep -c "^GATE: seat seat-win classifies 'wildcard', expected loopback$") $(printf '%s\n' "$wild_out" | grep -c 'n/a-windows')" \
    '1 0'
  if FAKE_WIN_ROWS="$win_lo" FAKE_WIN_RC=1 win_scan --seat 'seat-win windows 127.0.0.1' --expect-loopback >/dev/null 2>&1; then
    chk '--expect-loopback fails an inconclusive windows leg' passed failed
  else
    chk '--expect-loopback fails an inconclusive windows leg' ok ok
  fi

  # `expect=open` (kickoff Q1): a seat meant to stay on the LAN reports its
  # real class and does not fail the gate on its exposure — but an
  # inconclusive leg still fails it, and the marker shows in the report.
  if FAKE_WIN_ROWS="$win_wild" win_scan --seat 'seat-win windows 127.0.0.1 expect=open' \
      --expect-loopback >/dev/null 2>&1; then
    chk 'expect=open: a wildcard seat does not fail the gate' ok ok
  else
    chk 'expect=open: a wildcard seat does not fail the gate' failed ok
  fi
  open_json="$(FAKE_WIN_ROWS="$win_wild" win_scan --seat 'seat-win windows 127.0.0.1 expect=open' --json 2>/dev/null)"
  case "$open_json" in
    *'"on_node_class":"wildcard","expect":"open"'*) chk 'expect=open: the row keeps its real class and names the expectation' ok ok ;;
    *) chk 'expect=open: the row keeps its real class and names the expectation' "$open_json" '…"on_node_class":"wildcard","expect":"open"…' ;;
  esac
  if FAKE_WIN_ROWS="$win_wild" FAKE_WIN_RC=1 win_scan --seat 'seat-win windows 127.0.0.1 expect=open' \
      --expect-loopback >/dev/null 2>&1; then
    chk 'expect=open: an inconclusive on-node leg still fails the gate' passed failed
  else
    chk 'expect=open: an inconclusive on-node leg still fails the gate' ok ok
  fi
  if FAKE_WIN_ROWS="$win_wild" win_scan --seat 'seat-win windows no-such-host.invalid expect=open' \
      --expect-loopback >/dev/null 2>&1; then
    chk 'expect=open: an inconclusive external leg still fails the gate' passed failed
  else
    chk 'expect=open: an inconclusive external leg still fails the gate' ok ok
  fi
  # The legs must agree on a marked seat: an open external leg beside an
  # on-node `loopback` or `none` fails, naming the contradiction; its
  # control, open beside the wildcard bind that explains it (the live
  # mjolnir/saga shape), passes. The fake python3 makes the external leg
  # `open` with no real listener.
  contra_rc=0
  contra_err="$(FAKE_EXTERNAL_RESULT='v4=open v6=absent' PATH="$stage/fake-python:$PATH" FAKE_WIN_ROWS="$win_lo" \
      win_scan --seat 'seat-win windows 127.0.0.1 expect=open' --expect-loopback 2>&1 >/dev/null)" || contra_rc=$?
  chk 'expect=open: external open beside on-node loopback fails as a contradiction' \
    "$contra_rc $(printf '%s\n' "$contra_err" | grep -c "^GATE: seat seat-win (expect=open) .*classifies 'loopback': the legs contradict")" \
    '1 1'
  contra_rc=0
  contra_err="$(FAKE_EXTERNAL_RESULT='v4=absent v6=open' PATH="$stage/fake-python:$PATH" FAKE_WIN_ROWS='' \
      win_scan --seat 'seat-win windows 127.0.0.1 expect=open' --expect-loopback 2>&1 >/dev/null)" || contra_rc=$?
  chk 'expect=open: external open (v6) beside on-node none fails as a contradiction' \
    "$contra_rc $(printf '%s\n' "$contra_err" | grep -c "^GATE: seat seat-win (expect=open) .*classifies 'none': the legs contradict")" \
    '1 1'
  if FAKE_EXTERNAL_RESULT='v4=open v6=absent' PATH="$stage/fake-python:$PATH" FAKE_WIN_ROWS="$win_wild" \
      win_scan --seat 'seat-win windows 127.0.0.1 expect=open' --expect-loopback >/dev/null 2>&1; then
    chk 'expect=open: external open beside an on-node wildcard passes (the legs agree)' ok ok
  else
    chk 'expect=open: external open beside an on-node wildcard passes (the legs agree)' failed ok
  fi
  # The exemption is per seat: a second, unmarked seat in the same run is
  # still gated. Both seats ride the canned seam, which hands each its own
  # OS's rows (the canned command receives name and os): a Windows-shaped
  # wildcard for the marked seat, through the Windows filter and classifier,
  # and an `ss` wildcard for the unmarked one, which fails the gate unless the
  # exemption leaked to it. No box-dependent leg.
  per_os_canned="if [ \"\$2\" = windows ]; then printf '[0.0.0.0]:$closed_port\\r\\nEND listeners=3\\r\\n'; else printf 'LISTEN 0 128 0.0.0.0:$closed_port 0.0.0.0:*\\n'; fi"
  # The gate must fail, and ONLY because of the unmarked seat: its GATE
  # lines name seat-a and never the marked seat-win (a broken exemption on
  # seat-win would also fail the gate, and must not pass this check).
  leak_rc=0
  leak_err="$("$0" --port "$closed_port" --seat 'seat-win windows 127.0.0.1 expect=open' \
      --seat 'seat-a linux 127.0.0.1' --on-node-cmd "$per_os_canned" --expect-loopback 2>&1 >/dev/null)" || leak_rc=$?
  chk 'expect=open: the canned leak run fails the gate on the unmarked seat alone' \
    "$leak_rc $(printf '%s\n' "$leak_err" | grep -c '^GATE: seat seat-a ') $(printf '%s\n' "$leak_err" | grep -c '^GATE: seat seat-win ')" \
    '1 1 0'
  # The same through the REAL legs: the marked seat over win-pwsh (the fake
  # ssh), the unmarked one in place on this box (a closed port: `none`).
  real_rc=0
  real_err="$(FAKE_WIN_ROWS="$win_wild" win_scan --seat 'seat-win windows 127.0.0.1 expect=open' \
      --seat "$self_name $self_os 127.0.0.1 local" --expect-loopback 2>&1 >/dev/null)" || real_rc=$?
  chk 'expect=open: the real-leg leak run fails the gate on the unmarked seat alone' \
    "$real_rc $(printf '%s\n' "$real_err" | grep -c "^GATE: seat $self_name ") $(printf '%s\n' "$real_err" | grep -c '^GATE: seat seat-win ')" \
    '1 1 0'
  leak_json="$("$0" --port "$closed_port" --seat 'seat-win windows 127.0.0.1 expect=open' \
      --seat 'seat-a linux 127.0.0.1' --on-node-cmd "$per_os_canned" --json 2>/dev/null)"
  chk 'expect=open: each seat of the leak run classified by its own rows (by name)' \
    "$(printf '%s' "$leak_json" | python3 -c '
import json, sys
rows = {r["name"]: r for r in json.load(sys.stdin)["seats"]}
print(rows["seat-win"]["on_node_class"], rows["seat-win"].get("expect", "-"),
      rows["seat-a"]["on_node_class"], rows["seat-a"].get("expect", "-"))')" \
    'wildcard open wildcard -'
  # The exemption is named on the verdict surface: one EXEMPT line per
  # marked seat on stderr, and the header's "exempted" list, in seat order.
  exempt_err="$("$0" --port "$closed_port" --seat 'seat-win windows 127.0.0.1 expect=open' \
      --seat 'seat-a linux 127.0.0.1' --seat 'seat-w2 windows 127.0.0.1 expect=open' \
      --on-node-cmd "$per_os_canned" --json 2>&1 >"$stage/exempt.json")" || true
  chk 'expect=open: each marked seat prints one EXEMPT line, the unmarked none' \
    "$(printf '%s\n' "$exempt_err" | grep -c '^EXEMPT: seat seat-win (expect=open) ') $(printf '%s\n' "$exempt_err" | grep -c '^EXEMPT: seat seat-w2 (expect=open) ') $(printf '%s\n' "$exempt_err" | grep -c '^EXEMPT: seat seat-a ')" \
    '1 1 0'
  chk 'expect=open: the JSON header lists the exempted seats' \
    "$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["exempted"])' "$stage/exempt.json")" \
    "['seat-win', 'seat-w2']"
  chk 'an unmarked run carries an empty exempted list' \
    "$("$0" --port "$closed_port" --seat 'seat-a linux 127.0.0.1' --on-node-cmd "$lo_canned" --json | head -1)" \
    "{\"probe\":\"ssh-exposure\",\"port\":$closed_port,\"mode\":\"record\",\"exempted\":[],\"seats\":["
  # The canned seam keeps the Windows SHAPE check: an `ss` row on the scanned
  # port (so the port check alone would pass it) is `error` for a windows
  # seat; its control, a Windows-shaped row on the same port, classifies.
  canned_win_json="$("$0" --port "$closed_port" --seat 'seat-cw windows 127.0.0.1' \
      --on-node-cmd "printf 'LISTEN 0 128 0.0.0.0:$closed_port 0.0.0.0:*\\nEND listeners=3\\r\\n'" --json)"
  case "$canned_win_json" in
    *'"on_node_class":"error"'*) chk 'canned seam: a non-Windows row on the right port is error for a windows seat' ok ok ;;
    *) chk 'canned seam: a non-Windows row on the right port is error for a windows seat' "$canned_win_json" '…"on_node_class":"error"…' ;;
  esac
  canned_win_ok="$("$0" --port "$closed_port" --seat 'seat-cw windows 127.0.0.1' \
      --on-node-cmd "printf '[0.0.0.0]:$closed_port\\r\\nEND listeners=3\\r\\n'" --json)"
  case "$canned_win_ok" in
    *'"on_node_class":"wildcard"'*) chk 'canned seam: its control, a Windows row on the same port, classifies' ok ok ;;
    *) chk 'canned seam: its control, a Windows row on the same port, classifies' "$canned_win_ok" '…"on_node_class":"wildcard"…' ;;
  esac

  # A via target the REAL ssh cannot reach makes the on-node leg `error`
  # (never `loopback` by default), so the gate fails closed.
  if "$0" --port "$closed_port" --seat 'seat-w linux 127.0.0.1 via=no-such-host.invalid' \
      --expect-loopback >/dev/null 2>&1; then
    chk 'via=: an unreachable via target fails the gate' passed failed
  else
    chk 'via=: an unreachable via target fails the gate' ok ok
  fi
  for bad_spec in 'seat-x linux 127.0.0.1 local via=seat-x-mesh' 'seat-y linux 127.0.0.1 via=bad;name' \
      'seat-z linux 127.0.0.1 via=' 'seat-q linux 127.0.0.1 nonsense' \
      'seat-r windows 127.0.0.1 local' 'seat-o linux 127.0.0.1 expect=closed' \
      'seat-o linux 127.0.0.1 expect=open expect=open' 'seat-o linux 127.0.0.1 expect=open via=a via=b' \
      'seat-o linux 127.0.0.1 expect=open' 'seat-o macos 127.0.0.1 expect=open' \
      'seat-o linux 127.0.0.1 via=seat-o-mesh expect=open'; do
    if "$0" --port "$closed_port" --seat "$bad_spec" --on-node-cmd "$lo_canned" --json >/dev/null 2>&1; then
      chk "seat spec '$bad_spec' is refused" passed refused
    else
      chk "seat spec '$bad_spec' is refused" ok ok
    fi
  done

  printf 'FLEET_SEATS="\n# no seats\n   # still no seats\n"\n' >"$stage/empty-fleet.env"
  if "$0" --fleet-env "$stage/empty-fleet.env" --json >/dev/null 2>&1; then
    chk 'comment-only fleet input is rejected' passed failed
  else
    chk 'comment-only fleet input is rejected' ok ok
  fi
  # A file that never sets FLEET_SEATS is a usage error (exit 2), never the
  # bash-3.2 masked abort that read as a clean exit 0 in gate mode.
  printf '# no FLEET_SEATS at all\nother=value\n' >"$stage/no-seats-var.env"
  rc=0
  "$0" --fleet-env "$stage/no-seats-var.env" --expect-loopback --json >/dev/null 2>&1 || rc=$?
  chk 'a fleet.env without FLEET_SEATS exits 2' "$rc" 2
  # A fleet.env line other than FLEET_SEATS cannot rewrite the scan's state:
  # `expect_loopback=1` in the file must not turn a record run into a gate.
  printf 'FLEET_SEATS="\n%s %s 127.0.0.1 local\n"\nexpect_loopback=1\n' "$self_name" "$self_os" >"$stage/clobber.env"
  rc=0
  "$0" --port "$closed_port" --fleet-env "$stage/clobber.env" --json >/dev/null 2>&1 || rc=$?
  chk 'a fleet.env line cannot rewrite the scan state' "$rc" 0
  printf 'FLEET_SEATS="\n%s %s 127.0.0.1 local   # the operator box\n"\n' "$self_name" "$self_os" >"$stage/one-seat.env"
  one_seat_json="$("$0" --port "$closed_port" --fleet-env "$stage/one-seat.env" --json)"
  case "$one_seat_json" in
    *"\"name\":\"$self_name\""*'"on_node_class":"none"'*) chk '--fleet-env reads a seat file' ok ok ;;
    *) chk '--fleet-env reads a seat file' "$one_seat_json" "…\"name\":\"$self_name\"…\"on_node_class\":\"none\"…" ;;
  esac

  # (4) input validation: what reaches a remote shell or the JSON report is
  # a number or a name, never an operator's typo.
  for bad_port in '22;true' 70000 0 abc; do
    if "$0" --port "$bad_port" --seat 'seat-a linux 127.0.0.1' --on-node-cmd "$lo_canned" --json >/dev/null 2>&1; then
      chk "--port '$bad_port' is refused" passed refused
    else
      chk "--port '$bad_port' is refused" ok ok
    fi
  done
  if "$0" --port "$closed_port" --seat 'bad"name linux 127.0.0.1' --on-node-cmd "$lo_canned" --json >/dev/null 2>&1; then
    chk 'a seat name outside [A-Za-z0-9._-] is refused' passed refused
  else
    chk 'a seat name outside [A-Za-z0-9._-] is refused' ok ok
  fi

  printf '\nscan-ssh-exposure self-test: %d checks (%d skipped), %s\n' "$checks" "$skipped" "$([[ $fail == 0 ]] && echo OK || echo FAILED)"
  completed=1
  exit "$fail"
fi

# ---- the seat list ----
declare -a seats=()
if [[ ${#cli_seats[@]} -gt 0 ]]; then
  seats=("${cli_seats[@]}")
else
  # `--fleet-env` is the self-test's seam (an explicit flag, never an
  # environment variable a collection could inherit by accident); normal
  # runs always read the operator-owned, gitignored file beside this script.
  env_file="${fleet_env:-${here}/fleet.env}"
  if [[ ! -f "$env_file" ]]; then
    echo "error: ${env_file} not found (cp tools/fleet/fleet.env.example tools/fleet/fleet.env)" >&2
    exit 2
  fi
  # Read in a child shell: a line other than FLEET_SEATS (a stray `port=` or
  # `expect_loopback=`) must not rewrite this scan's own state, and a file
  # without FLEET_SEATS is a usage error with its own exit, never a masked
  # `${:?}` abort.
  FLEET_SEATS="$(bash -c 'source "$1" >/dev/null 2>&1; printf "%s" "${FLEET_SEATS:-}"' _ "$env_file")"
  if [[ -z "$FLEET_SEATS" ]]; then
    echo "error: set FLEET_SEATS in ${env_file} — one 'name os ssh-target' per line" >&2
    exit 2
  fi
  while IFS= read -r line; do
    line="${line%%#*}"
    line="${line#"${line%%[![:space:]]*}"}"
    line="${line%"${line##*[![:space:]]}"}"
    [[ -n "$line" ]] && seats+=("$line")
  done <<< "$FLEET_SEATS"
fi
if [[ ${#seats[@]} -eq 0 ]]; then
  echo "error: fleet seat list contains no seats" >&2
  exit 2
fi

# ---- run ----
rows_txt=""
rows_json=""
exempted_json=""
gate_fail=0
for spec in "${seats[@]}"; do
  read -r name os target m1 m2 m3 rest <<< "$spec"
  if [[ -z "${name:-}" || -z "${os:-}" || -z "${target:-}" || -n "${rest:-}" ]]; then
    echo "error: bad seat spec '$spec' (want 'name os ssh-target [local] [via=<ssh-target>] [expect=open]')" >&2
    exit 2
  fi
  # The name is the ONE operator-authored string that reaches the committed
  # report (table and JSON): letters, digits, dot, dash, underscore only.
  if ! [[ "$name" =~ ^[A-Za-z0-9._-]+$ ]]; then
    echo "error: seat name '$name' must match [A-Za-z0-9._-]+ (it is quoted into the report)" >&2
    exit 2
  fi
  case "$os" in
    linux|macos|windows) ;;
    *) echo "error: seat '$name' has os '$os' (want linux|macos|windows)" >&2; exit 2 ;;
  esac
  # Markers, in any order, each at most once: `local` and `via=<ssh-target>`
  # are exclusive (a local seat runs in place — nothing to ssh to). The via
  # value is an ssh target (an alias, `user@host`); it reaches `ssh` as one
  # argv word and never the report, so the charset is hygiene, not security.
  # `expect=open` is the only expectation defined: a typo must not silently
  # gate a seat the operator meant to exempt, or exempt one meant to gate.
  marker=""; via=""; expect=""
  for m in "${m1:-}" "${m2:-}" "${m3:-}"; do
    case "$m" in
      "") ;;
      local)
        [[ -z "$marker" ]] || { echo "error: seat '$name' repeats 'local'" >&2; exit 2; }
        marker=local ;;
      via=*)
        [[ -z "$via" ]] || { echo "error: seat '$name' repeats 'via='" >&2; exit 2; }
        via="${m#via=}"
        if ! [[ "$via" =~ ^[A-Za-z0-9._@:-]+$ ]]; then
          echo "error: seat '$name' has via='$via' (want an ssh target: [A-Za-z0-9._@:-]+)" >&2
          exit 2
        fi ;;
      expect=open)
        [[ -z "$expect" ]] || { echo "error: seat '$name' repeats 'expect='" >&2; exit 2; }
        expect=open ;;
      *) echo "error: seat '$name' has marker '$m' (only 'local', 'via=<ssh-target>' and 'expect=open' are defined)" >&2; exit 2 ;;
    esac
  done
  if [[ -n "$marker" && -n "$via" ]]; then
    echo "error: seat '$name' is both 'local' and 'via=': a local seat runs in place" >&2
    exit 2
  fi
  if [[ "$marker" == "local" && "$os" == "windows" ]]; then
    echo "error: seat '$name' is a 'local' windows seat: the in-place leg runs ss/netstat in bash" >&2
    exit 2
  fi
  # Decision 9 (re-amended): the Linux/macOS seats keep the loopback posture,
  # and only Windows seats stay on the LAN. A copied `expect=open` on any
  # other seat would exempt it from the gate with nothing but its row to say
  # so; refused here, never carried.
  if [[ "$expect" == "open" && "$os" != "windows" ]]; then
    echo "error: seat '$name' is a $os seat marked 'expect=open': only windows seats may stay on the LAN" >&2
    exit 2
  fi
  scan_seat "$name" "$os" "$target" "$marker" "$via"
  rows_txt+="$(printf '%-14s %-8s external[%s]  on-node[%s]%s' "$name" "$os" "$SEAT_EXTERNAL" "$SEAT_CLASS" \
    "${expect:+  expect[$expect]}")"$'\n'
  rows_json+="$(printf '  {"name":"%s","os":"%s","external_v4":"%s","external_v6":"%s","on_node_class":"%s"%s}' \
    "$name" "$os" "$SEAT_EXTERNAL_V4" "$SEAT_EXTERNAL_V6" "$SEAT_CLASS" "${expect:+,\"expect\":\"$expect\"}")"$',\n'
  if [[ "$expect" == "open" ]]; then
    # The exemption is named on the verdict surface, not only in its row:
    # one stderr line per marked seat, and the JSON header's list.
    echo "EXEMPT: seat $name (expect=open) classifies '$SEAT_CLASS', external ($SEAT_EXTERNAL): its exposure is not gated" >&2
    exempted_json+="${exempted_json:+,}\"$name\""
  fi
  if [[ "$expect_loopback" == 1 && "$expect" == "open" ]]; then
    # Exempt from the EXPOSURE checks only: "could not tell" still fails,
    # so a declared-open seat cannot hide a broken probe or a stale alias.
    if [[ "$SEAT_CLASS" == "error" || "$SEAT_CLASS" == "no-listener-or-unreachable" ]]; then
      echo "GATE: seat $name (expect=open) on-node leg was inconclusive ('$SEAT_CLASS')" >&2
      gate_fail=1
    fi
    if [[ "$SEAT_EXTERNAL_V4" == "unresolved" || "$SEAT_EXTERNAL_V6" == "unresolved" ||
          "$SEAT_EXTERNAL_V4" == "error" || "$SEAT_EXTERNAL_V6" == "error" ||
          ( "$SEAT_EXTERNAL_V4" == "absent" && "$SEAT_EXTERNAL_V6" == "absent" ) ]]; then
      echo "GATE: seat $name (expect=open) external probe was inconclusive ($SEAT_EXTERNAL)" >&2
      gate_fail=1
    fi
    # The legs must agree: something answers off the box, so the on-node
    # table must show a non-loopback bind. `none`/`loopback` beside an open
    # external leg means the table cannot explain what answered — the LAN
    # target resolving to another box, or a listener the cmdlet does not
    # list — and the exposure this marker accepts is not the one observed.
    if [[ ( "$SEAT_EXTERNAL_V4" == "open" || "$SEAT_EXTERNAL_V6" == "open" ) &&
          ( "$SEAT_CLASS" == "none" || "$SEAT_CLASS" == "loopback" ) ]]; then
      echo "GATE: seat $name (expect=open) answers on port $port from off the box ($SEAT_EXTERNAL) but its on-node leg classifies '$SEAT_CLASS': the legs contradict" >&2
      gate_fail=1
    fi
  elif [[ "$expect_loopback" == 1 ]]; then
    if [[ "$SEAT_CLASS" != "loopback" ]]; then
      echo "GATE: seat $name classifies '$SEAT_CLASS', expected loopback" >&2
      gate_fail=1
    fi
    if [[ "$SEAT_EXTERNAL_V4" == "open" || "$SEAT_EXTERNAL_V6" == "open" ]]; then
      echo "GATE: seat $name answers on port $port from off the box ($SEAT_EXTERNAL)" >&2
      gate_fail=1
    elif [[ "$SEAT_EXTERNAL_V4" == "unresolved" || "$SEAT_EXTERNAL_V6" == "unresolved" ||
            "$SEAT_EXTERNAL_V4" == "error" || "$SEAT_EXTERNAL_V6" == "error" ]]; then
      # Fail CLOSED: a probe that could not resolve or errored proves nothing,
      # and an inconclusive leg must never read as "not exposed".
      echo "GATE: seat $name external probe was inconclusive ($SEAT_EXTERNAL)" >&2
      gate_fail=1
    elif [[ "$SEAT_EXTERNAL_V4" == "absent" && "$SEAT_EXTERNAL_V6" == "absent" ]]; then
      echo "GATE: seat $name external probe resolved no address family ($SEAT_EXTERNAL)" >&2
      gate_fail=1
    fi
  fi
done

mode="$([[ "$expect_loopback" == 1 ]] && echo gate || echo record)"
if [[ "$as_json" == 1 ]]; then
  printf '{"probe":"ssh-exposure","port":%s,"mode":"%s","exempted":[%s],"seats":[\n%s\n]}\n' \
    "$port" "$mode" "$exempted_json" "${rows_json%,$'\n'}"
else
  printf '# ssh-exposure (port %s, %s)\n%s' "$port" "$mode" "$rows_txt"
fi

completed=1
if [[ "$expect_loopback" == 1 && "$gate_fail" == 1 ]]; then
  exit 1
fi
exit 0
