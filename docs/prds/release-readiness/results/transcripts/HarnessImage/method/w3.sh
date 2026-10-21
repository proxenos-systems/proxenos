# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W3 start: first run in this VM, then 4 repeats; every sample needs the HOME-resident binary.
for tool in claude pi; do
  chk "$tool" || { hh w=w3_first_$tool ms=-1 rc=98; continue; }
  i=1
  while [ $i -le 5 ]; do
    t0=$(now); "$tool" --version >"$HOME/w3.$tool.out" 2>&1; rc=$?; t1=$(now)
    if [ $i -eq 1 ]; then w="w3_first_$tool"; else w="w3_rep_$tool"; fi
    hh w=$w i=$i ms=$(ms $t0 $t1) rc=$rc
    i=$((i+1))
  done
  echo "HH_VER arm=$ARM $tool $(head -1 "$HOME/w3.$tool.out")"
done
