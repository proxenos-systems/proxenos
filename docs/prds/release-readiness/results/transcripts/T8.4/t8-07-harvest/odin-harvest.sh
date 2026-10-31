#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# rr-t8-b3 (owed t8/07): minimize the T8.4 odin fuzz corpus into seed sets, with
# the run's own ASan build. Per target: a fresh out-<t>/ holding the committed
# seeds by name, `-merge=1` from the kept run corpus (read, never modified; the
# merge cargo fuzz cmin wraps, without its in-place rename), then a `-runs=0`
# replay of the result to read its coverage.
set -uo pipefail
. "$HOME/.fleet-toolchain-env"
TREE="$HOME/fleet/proxenos-rr-t8-b3"
RUN="$HOME/fleet/rr-t8-b3-fuzz-out"
W="$HOME/fleet/rr-t8-07-merge"
[ ! -e "$W" ] || { echo "$W exists"; exit 2; }
mkdir -p "$W"
cd "$TREE" || exit 2
NIGHTLY="$(sed -n 's/^NIGHTLY=//p' scripts/fuzz.sh)"
FD=crates/proxenos-mesh-cert/fuzz
for t in voucher_decode verify_voucher verify_basic_voucher; do
  before="$(cd "$RUN/corpus-$t" && ls | sort | shasum -a 256 2>/dev/null || ls | sort | sha256sum)"
  mkdir -p "$W/out-$t" "$W/artifacts-$t"
  cp "$FD/corpus/$t/"* "$W/out-$t/"
  seeds="$(ls "$W/out-$t" | wc -l)"
  cargo "+$NIGHTLY" fuzz run --fuzz-dir "$FD" "$t" "$W/out-$t" "$RUN/corpus-$t" -- \
    -merge=1 -timeout=60 -artifact_prefix="$W/artifacts-$t/" >"$W/$t.merge.log" 2>&1
  m=$?
  cargo "+$NIGHTLY" fuzz run --fuzz-dir "$FD" "$t" "$W/out-$t" -- \
    -runs=0 -timeout=60 -artifact_prefix="$W/artifacts-$t/" >"$W/$t.replay.log" 2>&1
  r=$?
  after="$(cd "$RUN/corpus-$t" && ls | sort | shasum -a 256 2>/dev/null || ls | sort | sha256sum)"
  [ "$before" = "$after" ] && kept=unchanged || kept=CHANGED
  echo "$t: seeds $seeds, merged files $(ls "$W/out-$t" | wc -l), bytes $(du -sb "$W/out-$t" | cut -f1), largest $(ls -lS "$W/out-$t" | sed -n 2p | awk '{print $5}'); merge exit $m, replay exit $r; run corpus $kept; artifacts $(ls "$W/artifacts-$t" | wc -l)"
  grep -h 'MERGE-OUTER:.*new files\|MERGE-OUTER: .* added' "$W/$t.merge.log" | tail -1
  grep -hE 'INITED|DONE ' "$W/$t.replay.log" | tail -1 | cut -c1-120
done
