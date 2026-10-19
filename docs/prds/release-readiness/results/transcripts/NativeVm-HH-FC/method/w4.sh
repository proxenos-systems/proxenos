# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W4 driver: the node in-process ops, then the shell metadata scans + npm ls.
cat > "$HOME/w4.js" <<'JS'
__W4JS__
JS
node "$HOME/w4.js" "$HOME/.hhbench" "$ARM" "$REP"; rc=$?; [ $rc -eq 0 ] || hh w=w4_node rc=$rc
t0=$(now); nf=$(find "$HOME" -type f | wc -l); t1=$(now); hh w=w4e_find ms=$(ms $t0 $t1) rc=0 files=$nf
t0=$(now); kib=$(du -sk "$HOME" | cut -f1); t1=$(now); hh w=w4e_du ms=$(ms $t0 $t1) rc=0 kib=$kib
t0=$(now); npm ls -g --depth=0 >/dev/null 2>&1; rc=$?; t1=$(now); hh w=w4f_npmls ms=$(ms $t0 $t1) rc=$rc
