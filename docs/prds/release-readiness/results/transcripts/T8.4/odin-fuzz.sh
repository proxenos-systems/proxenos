#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# rr-t8-b3 (#789, T8.4): the three mesh-cert fuzz targets in PARALLEL, each in
# timed segments so cov/ft are read exactly at 45 and 60 minutes (the
# operator's stopping rule, 2026-10-30):
#   segment 1: 0-45 min; segment 2: 45-60 min; then, only if the 45->60 growth
#   is NOT trivial, segment 3: 60-120 min.
# Trivial (confirmed with the operator via proxenos-cf): no new cov edge AND ft
# up less than FT_PCT_TRIVIAL percent over the 45->60 window.
# Each segment is one libFuzzer process resuming from the same throwaway
# corpus, so its DONE line is that boundary's cov/ft. Every output line is
# timestamped (UTC). Ends on its own: at most 120 min per target.
# TEST=1 scales the segments to seconds (45 s / 15 s / 60 s) for a dry run.
set -uo pipefail
TREE="${TREE:-$HOME/fleet/proxenos-rr-t8-b3}"
OUT="${OUT:-$HOME/fleet/rr-t8-b3-fuzz-out}"
FT_PCT_TRIVIAL="${FT_PCT_TRIVIAL:-1}"
if [ "${TEST:-0}" = 1 ]; then T45=45 T15=15 T60=60; else T45=2700 T15=900 T60=3600; fi
[ -f "$HOME/.fleet-toolchain-env" ] && . "$HOME/.fleet-toolchain-env"
cd "$TREE" || exit 2
mkdir -p "$OUT"
NIGHTLY="$(sed -n 's/^NIGHTLY=//p' scripts/fuzz.sh)"
CARGO_FUZZ="$(sed -n 's/^CARGO_FUZZ=//p' scripts/fuzz.sh)"
ts() { while IFS= read -r l; do printf '%s %s\n' "$(date -u +%FT%TZ)" "$l"; done; }
echo "start $(date -u +%FT%TZ) head $(cat "$OUT/HEAD" 2>/dev/null) nightly $NIGHTLY cargo-fuzz $CARGO_FUZZ trivial: cov+0 and ft<+${FT_PCT_TRIVIAL}%"
rustup run "$NIGHTLY" rustc -V >/dev/null 2>&1 || rustup toolchain install "$NIGHTLY" --profile minimal || exit 3
cargo fuzz --version 2>/dev/null | grep -qx "cargo-fuzz $CARGO_FUZZ" \
  || CARGO_BUILD_JOBS=4 cargo install cargo-fuzz --locked --version "$CARGO_FUZZ" || exit 3
scripts/fuzz.sh preflight || exit 3
FD=crates/proxenos-mesh-cert/fuzz
TARGETS="voucher_decode verify_voucher verify_basic_voucher"
for t in $TARGETS; do
  CARGO_BUILD_JOBS=4 cargo "+$NIGHTLY" fuzz build --fuzz-dir "$FD" "$t" || exit 4
done
echo "built $(date -u +%FT%TZ)"

# One segment of $2 seconds for target $1; prints "cov ft" from its DONE line,
# or nothing when the segment did not end cleanly (a finding, or a fault).
seg() {
  local t="$1" secs="$2" rc
  cargo "+$NIGHTLY" fuzz run --fuzz-dir "$FD" "$t" "$OUT/corpus-$t" "$FD/corpus/$t" -- \
    -max_total_time="$secs" -timeout=60 -print_final_stats=1 \
    -artifact_prefix="$OUT/artifacts-$t/" 2>&1 | ts >>"$OUT/$t.log"
  rc="${PIPESTATUS[0]}"
  echo "$(date -u +%FT%TZ) segment ${secs}s exit $rc" >>"$OUT/$t.log"
  [ "$rc" = 0 ] || return "$rc"
  grep 'DONE ' "$OUT/$t.log" | tail -1 | sed -nE 's/.*cov: ([0-9]+) ft: ([0-9]+).*/\1 \2/p'
}

run_target() {
  local t="$1" m45 m60 end mins verdict
  mkdir -p "$OUT/corpus-$t" "$OUT/artifacts-$t"
  m45="$(seg "$t" "$T45")" || { echo "$t: FINDING or fault in 0-45 (exit $?), see $OUT/$t.log" >"$OUT/$t.summary"; return; }
  m60="$(seg "$t" "$T15")" || { echo "$t: FINDING or fault in 45-60 (exit $?); at 45: $m45" >"$OUT/$t.summary"; return; }
  set -- $m45; local c45=$1 f45=$2; set -- $m60; local c60=$1 f60=$2
  # ft growth in hundredths of a percent, integer arithmetic only.
  local dft=$(( (f60 - f45) * 10000 / f45 ))
  if [ "$c60" -le "$c45" ] && [ "$dft" -lt $(( FT_PCT_TRIVIAL * 100 )) ]; then
    end="$m60"; mins=60; verdict="stopped at 60 (trivial: cov +$((c60 - c45)), ft +$((dft / 100)).$(printf '%02d' $((dft % 100)))%)"
  else
    verdict="ran on (cov +$((c60 - c45)), ft +$((dft / 100)).$(printf '%02d' $((dft % 100)))%)"
    end="$(seg "$t" "$T60")" || { echo "$t: FINDING or fault in 60-120 (exit $?); at 45: $m45; at 60: $m60; $verdict" >"$OUT/$t.summary"; return; }
    mins=120
  fi
  echo "$t: ran ${mins} min, no finding; cov/ft at 45: $m45; at 60: $m60; at end: $end; $verdict; artifacts $(ls "$OUT/artifacts-$t" | wc -l | tr -d ' ')" >"$OUT/$t.summary"
}

for t in $TARGETS; do run_target "$t" & done
wait
echo "end $(date -u +%FT%TZ)"
cat "$OUT"/*.summary
