# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W8 recovery on the same F: does the folder stay usable?
hh w=w8r_state bin_pi=$([ -e "$npm_config_prefix/bin/pi" ] && echo present || echo absent) files=$(find "$HOME" -type f | wc -l)
t0=$(now); npm ls -g --depth=0 >"$HOME/w8r.ls" 2>&1; rc=$?; t1=$(now); hh w=w8r_npmls ms=$(ms $t0 $t1) rc=$rc
t0=$(now); npm cache verify >"$HOME/w8r.verify" 2>&1; rc=$?; t1=$(now); hh w=w8r_cacheverify ms=$(ms $t0 $t1) rc=$rc
t0=$(now); npm install -g --ignore-scripts "@earendil-works/pi-coding-agent@$PI" >"$HOME/w8r.install" 2>&1; rc=$?; t1=$(now); hh w=w8r_reinstall ms=$(ms $t0 $t1) rc=$rc
tail -2 "$HOME/w8r.install" | sed 's/^/HH_LOG /'
chk pi && { pi --version >/dev/null 2>&1; hh w=w8r_runs rc=$?; }
