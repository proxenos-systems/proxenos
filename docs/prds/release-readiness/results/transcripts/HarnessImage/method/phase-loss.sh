#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# FC loss window (n=3 per cache mode): which markers written 40..0 s before destroy survive into the next launch.
export RUN="$HOME/fleet/harness-image/runs/r1"
source "$HOME/fleet/harness-image/runner.sh"
daemon_start
W=900000
for arm in imgu imgw; do for n in 1 2 3; do
  echo "EXTRA loss $arm $n $(date -Is)" | tee -a "$RUN/hh.log"; img_retire "loss-$arm-$n-pre"; arm_cfg $arm
  vlaunch A-loss-$arm-$n "" $W "$(mkstep $arm /harness ext4 loss$n loss.sh)"
  vlaunch B-loss-$arm-$n "" $W "$(mkstep $arm /harness ext4 loss$n lossb.sh)"
done; done
echo "LOSS_DONE $(date -Is)" | tee -a "$RUN/hh.log"
