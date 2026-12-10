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
# /tmp quota use and limit in KiB (read from the kernel by quota_read; `na`
# when it cannot, and one `# quota:` line at the start says why).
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
  # Digits only (or `na` for no limit), so no other text can pass.
  quota_line=$(quota_read 2>/dev/null)
  [[ "$quota_line" =~ ^[0-9]+\ ([0-9]+|na)$ ]] || quota_line="na na"
  printf '%s %s%s' "$procs" "$dfs" "$quota_line"
}

# This user's own quota on /tmp, "used_kib limit_kib" (limit `na` when none),
# straight from the kernel, with no external tool; tmpfs has no
# block device for the old quotactl(2), so quotactl_fd(2) on an O_RDONLY fd of
# /tmp. Q_GETQUOTA on one's own uid needs no privilege. The layout is struct
# if_dqblk in <linux/quota.h>: bhardlimit is in 1 KiB blocks, curspace in
# bytes. 443 is quotactl_fd on x86_64 and aarch64 alike. On failure it prints
# nothing and exits with the errno; 200, which no errno uses, on any other
# architecture; 127 when there is no python3.
quota_read() {
  command -v python3 >/dev/null 2>&1 || return 127
  python3 -I -c '
import ctypes, os, sys
nr = {"x86_64": 443, "aarch64": 443}.get(os.uname().machine)
if nr is None:
    sys.exit(200)
class Dqblk(ctypes.Structure):
    _fields_ = [(f, ctypes.c_uint64) for f in ("bhardlimit", "bsoftlimit", "curspace", "ihardlimit",
                                                "isoftlimit", "curinodes", "btime", "itime")] + [("valid", ctypes.c_uint32)]
libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
fd = os.open("/tmp", os.O_RDONLY | os.O_DIRECTORY)
d = Dqblk()
# QCMD(Q_GETQUOTA = 0x800007, USRQUOTA = 0)
if libc.syscall(ctypes.c_long(nr), ctypes.c_long(fd), ctypes.c_long(0x800007 << 8),
                ctypes.c_long(os.getuid()), ctypes.byref(d)) != 0:
    sys.exit(ctypes.get_errno() or 1)
print(d.curspace // 1024, d.bhardlimit or "na")
'
}

# Why the quota columns read as they do, as one fixed token, so the public log
# says it with no text of the reader's own: absent (no python3), exit 200 (no
# quotactl_fd number for this architecture), exit N (the read failed with
# errno N), no limit (no hard limit for this user), unparsed (output not two
# numbers), or read.
quota_reason() {
  local out rc
  out=$(quota_read 2>/dev/null)
  rc=$?
  if [ "$rc" -eq 127 ]; then
    echo absent
  elif [ "$rc" -ne 0 ]; then
    echo "exit $rc"
  elif [[ "$out" =~ ^[0-9]+\ na$ ]]; then
    echo "no limit"
  elif [[ "$out" =~ ^[0-9]+\ [0-9]+$ ]]; then
    echo read
  else
    echo unparsed
  fi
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
    echo "# quota: $(quota_reason)"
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
    /^# quota: / { reason = substr($0, 10); next }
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
      clipped = ((13 in best) && (14 in best) && best[14] > 0 && best[13] >= best[14]) ? " (at the limit, clipped)" : ""
      printf "| runner user /tmp quota used, peak (KiB) of limit | %s of %s%s |\n", show(13), show(14), clipped
      printf "| quota reading | %s |\n", (reason == "" ? "na" : reason)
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
