#!/bin/bash
# gortyn/6.5 the operator's ONE confirmation for a drain trial (§4.3). Start it in its own Terminal
# window before the trial and leave it running. Press y (a letter: a focused Touch ID sheet ignores
# it — never Enter, Space or Esc) when A's sheet AND B1's Bitwarden prompt are both up. Each press
# stamps <the current drain dir>/confirm; drain.sh accepts only a press after its go-B-rest.
OPS="$HOME/grant-evidence/6-ops"
echo "confirm window ready — press y when A's Touch ID sheet AND B1's Bitwarden prompt are both visible"
while IFS= read -r -s -n1 k; do
  [ "$k" = y ] || continue
  d=$(cat "$OPS/drain/CURRENT" 2>/dev/null) || { echo "no drain running"; continue; }
  perl -MTime::HiRes=time,clock_gettime,CLOCK_MONOTONIC -e 'printf "y wall=%.6f mono=%.6f\n", time, clock_gettime(CLOCK_MONOTONIC)' > "$d/confirm.tmp"
  mv "$d/confirm.tmp" "$d/confirm"; echo "confirmed: $(cat "$d/confirm") -> $d"
done
