# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W1 cold install (empty cache + prefix, network).
[ ! -e "$HOME/.npm" ] || { echo "HH_NOT_COLD arm=$ARM"; exit 96; }
t0=$(now); npm install -g --loglevel=error "@anthropic-ai/claude-code@$CC" >"$HOME/w1cc.log" 2>&1; rc=$?; t1=$(now)
hh w=w1_cold_cc ms=$(ms $t0 $t1) rc=$rc
t0=$(now); npm install -g --ignore-scripts --loglevel=error "@earendil-works/pi-coding-agent@$PI" >"$HOME/w1pi.log" 2>&1; rc=$?; t1=$(now)
hh w=w1_cold_pi ms=$(ms $t0 $t1) rc=$rc
hh w=w1_size files=$(find "$HOME" -type f | wc -l) kib=$(du -sk "$HOME" | cut -f1) cache_kib=$(du -sk "$HOME/.npm" | cut -f1)
tail -3 "$HOME/w1cc.log" "$HOME/w1pi.log" 2>/dev/null | sed 's/^/HH_LOG /'
