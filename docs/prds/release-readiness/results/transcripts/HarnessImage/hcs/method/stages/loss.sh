# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Loss window (launch A, last step): markers written 40/20/10/5/2/0 s before the step ends (destroy follows at once).
mkdir -p "$HOME/loss"
for t in 40 20 10 5 2 0; do echo "$t" > "$HOME/loss/m$t"; case $t in 40) sleep 20;; 20) sleep 10;; 10) sleep 5;; 5) sleep 3;; 2) sleep 2;; esac; done
hh w=loss_written
