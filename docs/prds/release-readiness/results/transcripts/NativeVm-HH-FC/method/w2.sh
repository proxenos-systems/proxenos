# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W2 warm offline reinstall (cache from W1 in this VM; the W1 prefix deleted first, not timed).
case "$npm_config_prefix" in "$R/home/.npm-global") rm -rf "$npm_config_prefix";; *) echo "HH_BAD_PREFIX"; exit 94;; esac
t0=$(now); npm install -g --offline --loglevel=error "@anthropic-ai/claude-code@$CC" >"$HOME/w2cc.log" 2>&1; rc=$?; t1=$(now)
hh w=w2_warm_cc ms=$(ms $t0 $t1) rc=$rc
t0=$(now); npm install -g --offline --ignore-scripts --loglevel=error "@earendil-works/pi-coding-agent@$PI" >"$HOME/w2pi.log" 2>&1; rc=$?; t1=$(now)
hh w=w2_warm_pi ms=$(ms $t0 $t1) rc=$rc
