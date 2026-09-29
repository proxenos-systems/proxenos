#!/bin/bash
# gortyn/5.4: MEASURE the DEFERRED[ count at the fielded head 7d72e465 on odin (the gate's log cannot show them:
# gate.sh keeps a step's output only on FAIL, nextest hides a passing test's). Runs the gate's nextest step with
# --success-output immediate --no-fail-fast, in the stable remote-gate tree, under the fleet lock, after proving
# the tree's tracked files (outside .claude/) hash-equal to the commit — inside the lock, so no promotion races it.
set -uo pipefail
O=$HOME/m54-measure; cd $HOME/fleet/proxenos
{ echo "# start $(date -u +%FT%TZ) on $(hostname) in $PWD"
  sha256sum -c --quiet $O/manifest-7d72e465.sha256 && echo "MANIFEST OK: $(wc -l < $O/manifest-7d72e465.sha256) tracked files hash-equal to 7d72e465" || { echo "MANIFEST MISMATCH"; exit 3; }
  . "$HOME/.fleet-toolchain-env"; export PROXENOS_PREBUILT_BASE_IMAGE="$HOME/.cache/proxenos-base-image-real.tar.zst"
  cargo --version; cargo nextest --version | head -1; rustc --version
  cargo nextest run --workspace --success-output immediate --no-fail-fast > $O/nextest.log 2>&1; echo "nextest exit=$?"
  echo "# end $(date -u +%FT%TZ)"; } > $O/measure.txt 2>&1
touch $O/DONE
