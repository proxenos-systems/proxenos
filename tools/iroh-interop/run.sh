#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The iroh cross-version interop matrix (README.md beside this file; first
# run for record T13n). panoptest suite `iroh-interop-matrix` (generic
# parser, expect = pass):
#
#   exit 0     every one of the 16 cells passed AND all 4 negative controls
#              failed (MET);
#   exit 1     the matrix ran in full, and a cell failed or a control passed
#              (VIOLATED);
#   SIGKILL    the instrument did not measure: a build failed, a role never
#              came up, a process reported versions other than its cell's,
#              or the cell or control count is not exactly 16 / 4. An
#              `INSTRUMENT:` line names the fault, and panoptest records
#              instrument_error (the discriminate-doc convention).
#
# Matrix: relay {old,new} x acceptor {old,new} x dialer {old,new} x mode
# {relay-only,direct}; per relay, one control per dialer: a dial to an
# endpoint id nobody holds must fail.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/iroh-interop.XXXXXX")"
pids=()
cleanup() { for p in ${pids[@]+"${pids[@]}"}; do kill "$p" 2>/dev/null; done; wait 2>/dev/null; }
trap cleanup EXIT
instrument() { echo "INSTRUMENT: $*"; cleanup; kill -9 $$; }

# The two sides and the versions each must report.
sides=(12 14)
want() {
  case "$1" in
    12) echo "iroh=1.2.0 noq=1.3.0 iroh-relay=1.2.0" ;;
    14) echo "iroh=1.4.1 noq=1.4.0 iroh-relay=1.4.1" ;;
  esac
}

for v in "${sides[@]}"; do
  d="$work/v$v"; mkdir -p "$d/src"
  cp "$here/v$v/Cargo.toml.pinned" "$d/Cargo.toml"
  cp "$here/v$v/Cargo.lock.pinned" "$d/Cargo.lock"
  cp "$here/build.rs" "$d/build.rs"
  cp "$here/src/main.rs" "$d/src/main.rs"
  echo ">> build v$v (--locked)"
  (cd "$d" && cargo build --locked --quiet) || instrument "v$v failed to build"
  got="$("$d/target/debug/peer" version)"
  [ "$got" = "$(want "$v")" ] || instrument "v$v reports '$got', want '$(want "$v")'"
  echo "v$v: $got"
done
bin() { printf '%s' "$work/v$1/target/debug/peer"; }
has() { grep -qF -- "$2" <<<"$1" || instrument "$3: '$1' lacks '$2'"; }

cells=0 passed=0 controls=0 controls_failed=0 bad=()
for r in "${sides[@]}"; do
  "$(bin "$r")" relay 127.0.0.1:0 >"$work/relay$r.out" 2>"$work/relay$r.err" &
  rpid=$!; pids+=("$rpid")
  for _ in $(seq 100); do grep -q READY "$work/relay$r.out" 2>/dev/null && break; sleep 0.1; done
  ready="$(grep READY "$work/relay$r.out" || true)"
  [ -n "$ready" ] || instrument "relay v$r never came up: $(cat "$work/relay$r.err")"
  has "$ready" "$(want "$r")" "relay v$r"
  url="$(awk '/READY/{print $2}' <<<"$ready")"
  echo "== $ready"
  for a in "${sides[@]}"; do for d in "${sides[@]}"; do for mode in relay-only direct; do
    f="$work/addr-$r-$a-$d-$mode"; alog="$f.accept.log"
    "$(bin "$a")" accept "$url" "$f" "$mode" 2>"$alog" &
    apid=$!; pids+=("$apid")
    for _ in $(seq 200); do [ -s "$f" ] && break; sleep 0.1; done
    [ -s "$f" ] || instrument "acceptor v$a never came online on relay v$r ($mode): $(cat "$alog")"
    has "$(grep ACCEPT "$alog")" "$(want "$a")" "acceptor v$a"
    line="$(timeout 90 "$(bin "$d")" dial "$url" "$f" "$mode" 2>"$f.dial.log")"; rc=$?
    kill "$apid" 2>/dev/null; wait "$apid" 2>/dev/null
    cells=$((cells+1))
    echo "relay=v$r acceptor=v$a dialer=v$d rc=$rc $line"
    if [ "$rc" = 0 ]; then
      has "$line" "$(want "$d")" "dialer v$d"
      passed=$((passed+1))
    else
      bad+=("r$r a$a d$d $mode: $(tail -1 "$f.dial.log")")
    fi
  done; done; done
  for d in "${sides[@]}"; do
    f="$work/addr-control-$r-$d"; t="$work/throwaway-$r-$d"
    "$(bin "$d")" accept "$url" "$t" relay-only 2>/dev/null &
    tpid=$!; pids+=("$tpid")
    for _ in $(seq 200); do [ -s "$t" ] && break; sleep 0.1; done
    [ -s "$t" ] || instrument "control acceptor v$d never came online on relay v$r"
    kill "$tpid" 2>/dev/null; wait "$tpid" 2>/dev/null
    printf '%s\n%s\n' "$(head -1 "$t")" "$url" >"$f"
    timeout 90 "$(bin "$d")" dial "$url" "$f" relay-only >"$f.out" 2>&1; rc=$?
    controls=$((controls+1))
    echo "CONTROL relay=v$r dialer=v$d (an unheld endpoint id) rc=$rc: $(tail -1 "$f.out")"
    if [ "$rc" != 0 ]; then controls_failed=$((controls_failed+1)); else bad+=("CONTROL r$r d$d PASSED"); fi
  done
  kill "$rpid" 2>/dev/null; wait "$rpid" 2>/dev/null
done

[ "$cells" = 16 ] || instrument "ran $cells cells, want 16"
[ "$controls" = 4 ] || instrument "ran $controls controls, want 4"
echo "SUMMARY cells=$cells passed=$passed controls=$controls controls_failed=$controls_failed"
for b in ${bad[@]+"${bad[@]}"}; do echo "BAD $b"; done
[ "$passed" = 16 ] && [ "$controls_failed" = 4 ]
