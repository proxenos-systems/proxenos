#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The iroh cross-version interop matrix (README.md beside this file; first
# run for record T13n). panoptest suite `iroh-interop-matrix` (parser
# `declared`, expect = pass): a measured run writes {"run": 20, "failed": M}
# to PANOPTEST_COUNTS_FILE when it is set, the 16 cells and 4 negative
# controls, M counting each cell that failed and each control that connected.
#
#   exit 0     every one of the 16 cells passed AND all 4 negative controls
#              failed (MET);
#   exit 1     the matrix ran in full, and a cell failed or a control passed
#              (VIOLATED);
#   exit 3     the instrument did not measure: a build failed, a role never
#              came up, a process reported versions other than its cell's,
#              a control's dial exited with anything but CONNECT_TIMED_OUT
#              (3) or 0, timeout(1) is missing, or the cell or control count is
#              not exactly 16 / 4. An `INSTRUMENT:` line names the fault, no
#              counts are written, and panoptest records instrument_error.
#
# Matrix: relay {old,new} x acceptor {old,new} x dialer {old,new} x mode
# {relay-only,direct}; per relay, one control per dialer: a dial to an
# endpoint id nobody holds must time out unconnected (exit CONNECT_TIMED_OUT). A cell
# passes only with both stream echoes, all 20 datagrams, the expected path,
# and on both ends the key exchange group kx_want names: the post-quantum
# hybrid between two new ends, X25519 where either end is old. A wrong group
# fails the cell once; a connected cell with no group read on an end (no kx=,
# kx=none or kx=undowncastable) is an instrument fault. A cell whose dial
# failed is a failed cell, and no group is asked of it.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
# Sources and per-run logs go to a fresh scratch dir (kilobytes). Each side
# builds into a persistent cache dir KEYED BY ITS SOURCES' sha256 (build.rs,
# src/main.rs and that side's two .pinned files), and the binaries run from
# there, never copied. A rerun of the same sources reuses its build, and a run
# of different sources (another checkout, a probe copy) builds into its own
# dir, so no run can execute another tree's binary. cargo's own target-dir
# lock serializes two concurrent builds of the same sources. Nothing is
# deleted: the cache grows by one dir per distinct source set.
work="$(mktemp -d "${TMPDIR:-/tmp}/iroh-interop.XXXXXX")"
cache="${IROH_INTEROP_CACHE:-$HOME/.cache/proxenos-iroh-interop}"
sha256() { if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi; }
pids=()
cleanup() { for p in ${pids[@]+"${pids[@]}"}; do kill "$p" 2>/dev/null; done; wait 2>/dev/null; }
trap cleanup EXIT
# The EXIT trap runs cleanup.
instrument() { echo "INSTRUMENT: $*"; exit 3; }
command -v timeout >/dev/null || instrument "no timeout(1) on PATH"
# The dialer's exit status when no connection establishes in its 20 s bound
# (CONNECT_TIMED_OUT in src/main.rs): the one status a negative control
# accepts. An immediate connect error (CONNECT_ERROR, 4) is a broken dial.
connect_timed_out=3

# The two sides and the versions each must report.
sides=(12 14)
want() {
  case "$1" in
    12) echo "iroh=1.5.0 noq=1.5.0 iroh-relay=1.5.0" ;;
    14) echo "iroh=1.7.0 noq=1.7.0 iroh-relay=1.7.0" ;;
  esac
}
# The group both ends must agree when acceptor $1 meets dialer $2.
kx_want() {
  if [ "$1" = 14 ] && [ "$2" = 14 ]; then echo X25519MLKEM768; else echo X25519; fi
}
# Instrument fault unless line $1 ends in a group read (kx= is its last
# field); $2 names the end.
kx_read() {
  if ! grep -q -- ' kx=[^ ]*$' <<<"$1" || grep -qE -- ' kx=(none|undowncastable)$' <<<"$1"; then
    instrument "$2: no key exchange group read in '$1'"
  fi
}

for v in "${sides[@]}"; do
  d="$work/v$v"; mkdir -p "$d/src"
  cp "$here/v$v/Cargo.toml.pinned" "$d/Cargo.toml"
  cp "$here/v$v/Cargo.lock.pinned" "$d/Cargo.lock"
  cp "$here/build.rs" "$d/build.rs"
  cp "$here/src/main.rs" "$d/src/main.rs"
  echo ">> build v$v (--locked)"
  key="$(cat "$here/build.rs" "$here/src/main.rs" "$here/v$v/Cargo.toml.pinned" \
    "$here/v$v/Cargo.lock.pinned" | sha256 | cut -c1-16)"
  target="$cache/v$v-$key"
  (cd "$d" && CARGO_TARGET_DIR="$target" cargo build --locked --quiet) \
    || instrument "v$v failed to build"
  echo "$target/debug/peer" > "$work/bin-v$v"
  got="$("$target/debug/peer" version)"
  [ "$got" = "$(want "$v")" ] || instrument "v$v reports '$got', want '$(want "$v")'"
  echo "v$v: $got"
done
bin() { cat "$work/bin-v$1"; }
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
      kxline="$(grep '^KX ' "$alog" || true)"
      [ -n "$kxline" ] || instrument "acceptor v$a logged no KX line on relay v$r ($mode)"
      has "$kxline" "$(want "$a")" "acceptor v$a"
      kx_read "$line" "dialer v$d"
      kx_read "$kxline" "acceptor v$a"
      # Matched whole, as each line's last field: X25519 is a prefix of
      # X25519MLKEM768.
      kx="$(kx_want "$a" "$d")"
      if grep -q -- " kx=$kx$" <<<"$line" && grep -q -- " kx=$kx$" <<<"$kxline"; then
        passed=$((passed+1))
      else
        bad+=("r$r a$a d$d $mode: want kx=$kx on both ends; got '$line' / '$kxline'")
      fi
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
    if [ "$rc" = "$connect_timed_out" ]; then
      controls_failed=$((controls_failed+1))
    elif [ "$rc" = 0 ]; then
      bad+=("CONTROL r$r d$d PASSED")
    else
      instrument "control dial on relay v$r from v$d exited $rc, not CONNECT_TIMED_OUT ($connect_timed_out): $(tail -1 "$f.out")"
    fi
  done
  kill "$rpid" 2>/dev/null; wait "$rpid" 2>/dev/null
done

[ "$cells" = 16 ] || instrument "ran $cells cells, want 16"
[ "$controls" = 4 ] || instrument "ran $controls controls, want 4"
echo "SUMMARY cells=$cells passed=$passed controls=$controls controls_failed=$controls_failed"
if [ -n "${PANOPTEST_COUNTS_FILE:-}" ]; then
  printf '{"run": %d, "failed": %d}\n' $((cells + controls)) $((cells - passed + controls - controls_failed)) \
    >"$PANOPTEST_COUNTS_FILE" || instrument "could not write the counts to $PANOPTEST_COUNTS_FILE"
fi
for b in ${bad[@]+"${bad[@]}"}; do echo "BAD $b"; done
[ "$passed" = 16 ] && [ "$controls_failed" = 4 ]
