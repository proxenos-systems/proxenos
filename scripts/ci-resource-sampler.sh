#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# An informational resource sampler for the Linux CI jobs on the self-hosted
# guests. It never fails a job: every exit is 0, and ci.yml runs each of its
# steps with continue-on-error.
#
#   ci-resource-sampler.sh start   background the loop (lowest CPU and I/O priority)
#   ci-resource-sampler.sh stop    end it, record its CPU time and log size, and
#                                  write a peak table to $GITHUB_STEP_SUMMARY
#
# Every 5 s the loop appends one line of numbers to
# $RUNNER_TEMP/resource-sampler.log: pressure stall averages (avg10) from
# /proc/pressure, MemAvailable and swap in use from /proc/meminfo, used and size
# in KiB of /tmp and of the workspace's filesystem (df), and the runner user's
# /tmp quota use and limit in KiB (quota; `na` without the tool or a quota).
# It reads only; it walks no tree and writes nothing but its log. The log and
# the summary are public with the repository, so only numbers reach them: no
# host name, address, user name, path or device.
#
# Bounds: the log stops at 1 MiB with one line saying so, and the loop ends
# itself after 3 h, past every job's timeout, if the stop step never runs.

set -u

dir="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
log="$dir/resource-sampler.log"
pidfile="$dir/resource-sampler.pid"
interval=5
cap_bytes=$((1024 * 1024))
deadline_s=$((3 * 3600))
fields="t_s cpu_some mem_some mem_full io_some io_full memavail_kib swapused_kib tmp_used_kib tmp_size_kib work_used_kib work_size_kib tmpq_used_kib tmpq_limit_kib"

# One line of numbers, the fields above after t_s.
sample() {
  local procs dfs quota_line
  procs=$(awk '
    FILENAME ~ /pressure/ {
      split(FILENAME, p, "/"); kind = p[4]
      for (i = 2; i <= NF; i++) if ($i ~ /^avg10=/) { sub(/^avg10=/, "", $i); v[kind "_" $1] = $i }
      next
    }
    $1 == "MemAvailable:" { avail = $2 }
    $1 == "SwapTotal:" { st = $2 }
    $1 == "SwapFree:" { sf = $2 }
    END {
      n = split("cpu_some memory_some memory_full io_some io_full", k, " ")
      for (i = 1; i <= n; i++) printf "%s ", ((k[i] in v) ? v[k[i]] : "na")
      printf "%s %s", (avail == "" ? "na" : avail), ((st == "" || sf == "") ? "na" : st - sf)
    }' /proc/pressure/cpu /proc/pressure/memory /proc/pressure/io /proc/meminfo 2>/dev/null)
  [ -n "$procs" ] || procs="na na na na na na na"
  # -P keeps each filesystem on one line; only the numeric columns are kept.
  dfs=$(df -Pk /tmp "${GITHUB_WORKSPACE:-$PWD}" 2>/dev/null |
    awk 'NR > 1 && $3 ~ /^[0-9]+$/ { printf "%s %s ", $3, $2; n++ } END { while (n++ < 2) printf "na na "; }')
  # `quota -f /tmp` reports this user on /tmp alone; its last line is the
  # filesystem's: blocks (a trailing * when over the soft limit) and, two
  # fields on, the hard limit. Digits only, so no other text can pass.
  quota_line=$(quota -w -f /tmp 2>/dev/null |
    awk 'END { b = $2; l = $4; gsub(/[^0-9]/, "", b); gsub(/[^0-9]/, "", l); if (b == "") b = "na"; if (l == "") l = "na"; printf "%s %s", b, l }')
  [ -n "$quota_line" ] || quota_line="na na"
  printf '%s %s%s' "$procs" "$dfs" "$quota_line"
}

loop() {
  local written line
  written=$(wc -c <"$log" 2>/dev/null | tr -d ' ')
  written=${written:-0}
  SECONDS=0
  while :; do
    if [ "$SECONDS" -ge "$deadline_s" ]; then
      echo "# stopped: deadline ${deadline_s} s" >>"$log"
      exit 0
    fi
    line="$SECONDS $(sample)"
    written=$((written + ${#line} + 1))
    if [ "$written" -ge "$cap_bytes" ]; then
      echo "# stopped: log cap ${cap_bytes} bytes" >>"$log"
      exit 0
    fi
    echo "$line" >>"$log"
    sleep "$interval"
  done
}

start() {
  if [ ! -r /proc/pressure/cpu ]; then
    echo "resource sampler: /proc/pressure is not readable here; not started"
    return
  fi
  {
    echo "# resource sampler: interval ${interval} s, log cap ${cap_bytes} bytes, deadline ${deadline_s} s; psi = avg10, sizes in KiB"
    echo "# $fields"
  } >"$log" || return
  local prio=(nice -n 19)
  if ionice -c 3 true 2>/dev/null; then
    prio+=(ionice -c 3)
  fi
  # nice and ionice exec, so $! stays the loop's pid.
  "${prio[@]}" bash "$0" loop </dev/null >/dev/null 2>&1 &
  echo "$!" >"$pidfile"
  echo "resource sampler: started (${prio[*]})"
}

# The peak of each column (the minimum of MemAvailable), as Markdown rows.
peaks() {
  awk -v fields="$fields" -v interval="$interval" '
    BEGIN { n = split(fields, name, " ") }
    /^#/ { next }
    {
      samples++
      for (i = 1; i <= n; i++) {
        if ($i == "na" || $i == "") continue
        if (!(i in best) || (name[i] == "memavail_kib" ? $i + 0 < best[i] : $i + 0 > best[i])) best[i] = $i + 0
      }
    }
    function show(i) { return (i in best) ? best[i] : "na" }
    END {
      printf "| samples (every %s s) | %d |\n", interval, samples
      printf "| pressure avg10, peak: cpu some / memory some, full / io some, full | %s / %s, %s / %s, %s |\n", show(2), show(3), show(4), show(5), show(6)
      printf "| MemAvailable, lowest (KiB) | %s |\n", show(7)
      printf "| swap in use, peak (KiB) | %s |\n", show(8)
      printf "| /tmp used, peak (KiB) of size | %s of %s |\n", show(9), show(10)
      printf "| workspace filesystem used, peak (KiB) of size | %s of %s |\n", show(11), show(12)
      printf "| runner user /tmp quota used, peak (KiB) of limit | %s of %s |\n", show(13), show(14)
    }' "$log"
}

stop() {
  local pid="" cpu="na" ticks hz bytes
  [ -r "$pidfile" ] && pid=$(cat "$pidfile")
  # Only a live process running this script is ours: a pid can be reused.
  if [ -n "$pid" ] && tr '\0' ' ' 2>/dev/null <"/proc/$pid/cmdline" | grep -q 'ci-resource-sampler.sh loop'; then
    # Fields 14-17 (utime, stime, cutime, cstime) in clock ticks; the comm
    # field can hold spaces, so count from after its closing parenthesis.
    ticks=$(sed 's/.*) //' "/proc/$pid/stat" 2>/dev/null | awk '{ print $12 + $13 + $14 + $15 }')
    hz=$(getconf CLK_TCK 2>/dev/null)
    if [ -n "$ticks" ] && [ -n "$hz" ]; then
      cpu=$(awk -v t="$ticks" -v h="$hz" 'BEGIN { printf "%.2f", t / h }')
    fi
    kill "$pid" 2>/dev/null
    rm -f "$pidfile"
  else
    echo "resource sampler: no running sampler to stop"
  fi
  [ -r "$log" ] || return
  bytes=$(wc -c <"$log" | tr -d ' ')
  echo "# stop: sampler cpu ${cpu} s, log ${bytes} bytes before this line" >>"$log"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    {
      echo "### Resource sampler (informational; owed t13/144)"
      echo
      echo "| measure | value |"
      echo "|---|---|"
      peaks
      echo "| sampler CPU time (s) | ${cpu} |"
      echo "| sampler log (bytes) | ${bytes} |"
    } >>"$GITHUB_STEP_SUMMARY"
  fi
  echo "resource sampler: stopped; cpu ${cpu} s, log ${bytes} bytes"
}

case "${1:-}" in
  start) start ;;
  stop) stop ;;
  loop) loop ;;
  *) echo "usage: ci-resource-sampler.sh start|stop" >&2 ;;
esac
exit 0
