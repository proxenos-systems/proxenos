# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W3s-skip: an emulated skip-if-installed setup (version check; install only on mismatch), on THIS home.
T0=$(now)
t0=$(now); v=$(claude --version 2>/dev/null | awk '{print $1}')
if [ "$v" = "$CC" ]; then a=skip; rc=0; else a=install; npm install -g "@anthropic-ai/claude-code@$CC" >"$HOME/w3sk.cc.log" 2>&1; rc=$?; fi; t1=$(now)
hh w=w3sskip_cc ms=$(ms $t0 $t1) rc=$rc action=$a
t0=$(now); v=$(pi --version 2>/dev/null | tail -1)
if [ "$v" = "$PI" ]; then a=skip; rc=0; else a=install; npm install -g --ignore-scripts "@earendil-works/pi-coding-agent@$PI" >"$HOME/w3sk.pi.log" 2>&1; rc=$?; fi; t1=$(now)
hh w=w3sskip_pi ms=$(ms $t0 $t1) rc=$rc action=$a
hh w=w3sskip_total ms=$(ms $T0 $(now)) rc=0
