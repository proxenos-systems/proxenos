#!/usr/bin/env bash
# K1's look from outside (rr-1055-red-2). Reads only. For every micro-VM scope that is NEW since the start it saves, at about
# 0.3, 1, 4, 14, 60 and 110 s of its life, every readable file of the scope's cgroup and of each parent up to the user manager's folder,
# and the scheduling facts of each thread of the VMM. It ends when the file $OUT/stop is there, or after 300 s.
# usage: k1-watch.sh OUT
set -u
OUT=$1
U=$(id -u)
TOP="/sys/fs/cgroup/user.slice/user-$U.slice/user@$U.service"
SL="$TOP/proxenos.slice/proxenos-vm.slice"
declare -A SEEN BORN TAKEN
for d in "$SL"/proxenos-vm-*.slice/proxenos-vm-*.scope; do [ -d "$d" ] && SEEN[$d]=1; done
now() { date +%s%3N; }
dump() { # scope dir, mark
  local d=$1 f p t to
  to="$OUT/$(basename "$1" .scope).$2.txt"
  { echo "# $(date -Is) $2 ms after the scope was seen"
    while :; do
      echo "=== DIR $d"
      for f in "$d"/*; do
        if [ -f "$f" ] && [ -r "$f" ]; then echo "--- $(basename "$f")"; head -c 65536 "$f" 2>&1; fi
      done
      [ "$d" = "$TOP" ] && break
      d=$(dirname "$d")
      case "$d" in "$TOP"*) ;; *) break ;; esac
    done
    for p in $(cat "$1/cgroup.procs" 2>/dev/null); do
      echo "=== PROCESS"
      for f in autogroup oom_score_adj; do echo "--- $f"; cat "/proc/$p/$f" 2>&1; done
      for t in /proc/"$p"/task/*; do
        echo "=== THREAD $(cat "$t/comm" 2>/dev/null)"
        for f in stat schedstat sched wchan; do echo "--- $f"; cat "$t/$f" 2>&1; echo; done
        chrt -p "$(basename "$t")" 2>&1
      done
    done
  } > "$to" 2>&1
}
end=$(($(now) + 300000))
while [ ! -e "$OUT/stop" ] && [ "$(now)" -lt "$end" ]; do
  for d in "$SL"/proxenos-vm-*.slice/proxenos-vm-*.scope; do
    [ -d "$d" ] || continue
    [ -z "${SEEN[$d]:-}" ] || continue
    [ -n "${BORN[$d]:-}" ] || { BORN[$d]=$(now); echo "$(date -Is) scope seen: $(basename "$d")" >> "$OUT/watch.log"; }
    age=$(($(now) - BORN[$d]))
    for mark in 300 1000 4000 14000 60000 110000; do
      if [ "$age" -ge "$mark" ] && [ -z "${TAKEN[$d.$mark]:-}" ]; then TAKEN[$d.$mark]=1; dump "$d" "$mark"; fi
    done
  done
  sleep 0.05
done
echo "$(date -Is) watch ended" >> "$OUT/watch.log"
