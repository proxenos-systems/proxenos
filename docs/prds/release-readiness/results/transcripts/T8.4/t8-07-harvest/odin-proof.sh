#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# rr-t8-b3 (owed t8/07): the archive replay proof, under fleet-lock on odin. Run
# after copying scripts/fuzz.sh and the three zips into the kept tree. Its last
# line exits 2 under pipefail when no temp dir is left, which is the good case.
set -uo pipefail
. "$HOME/.fleet-toolchain-env"
cd "$HOME/fleet/proxenos-rr-t8-b3"
sha256sum crates/proxenos-mesh-cert/fuzz/corpus/*.zip | sed "s# .*/# #"
for t in voucher_decode verify_voucher verify_basic_voucher; do
  scripts/fuzz.sh replay $t > "$HOME/fleet/rr-t8-07-merge/$t.proof.log" 2>&1; echo "$t exit $?"
  grep -hE "Compiling proxenos-mesh-cert|seed corpus: files|DONE |replayed clean|INSTRUMENT" "$HOME/fleet/rr-t8-07-merge/$t.proof.log" | cut -c1-110
done
ls /tmp/tmp.* 2>/dev/null | wc -l
