#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# X1 cross-client locks, W7 growth, W8 failure/recovery.
export RUN="$HOME/fleet/nativevm-hh/runs/r1"
source "$HOME/fleet/nativevm-hh/runner.sh"
daemon_start
W=900000
# ---- X1: host <-> guest lock exclusion on the same share file ----
F="$RUN/f/x1"; mkdir -p "$F"
vlaunch X1 "$F" $W "$(mkstep share /workspace 9p x1 xlock.sh)" &
lp=$!
for kind in flock fcntl; do
  opt=""; [ $kind = fcntl ] && opt=--fcntl
  until [ -e "$F/LOCKED.$kind" ]; do sleep 0.5; done; sleep 1
  if flock $opt -n -x "$F/home/.hhxlock" true; then r=FAIL_no_exclusion; else r=PASS_excluded; fi
  echo "X1 HH arm=share rep=x1 w=x1_host_probe_while_guest_holds kind=$kind result=$r" | tee -a "$RUN/hh.log"
  sleep 12
  flock $opt -x "$F/home/.hhxlock" sh -c ": > '$F/HOSTLOCKED.$kind'; sleep 6"
  : > "$F/HOSTDONE.$kind"
done
wait $lp
# ---- W7: disk growth over 8 launches on one folder ----
F="$RUN/f/w7"; mkdir -p "$F"
vlaunch W7-1 "$F" $W "$(mkstep share /workspace 9p w7-1 w1.sh w6a.sh)"
for i in 1 2 3 4 5 6 7 8; do
  [ $i -gt 1 ] && vlaunch W7-$i "$F" $W "$(mkstep share /workspace 9p w7-$i w3s.sh)" "$(mkstep share /workspace 9p w7-$i w7.sh)"
  echo "W7GROW launch=$i bytes=$(du -sb "$F/home" | cut -f1) files=$(find "$F/home" -type f | wc -l) npm_logs=$(command ls "$F/home/.npm/_logs" 2>/dev/null | wc -l) tmp_claude=$(find "$F/home" -maxdepth 1 -name 'claude-*' | wc -l) cc_socks=$(find "$F/home/cc-socks" -mindepth 1 2>/dev/null | wc -l) telemetry=$(find "$F/home/.claude/telemetry" -type f 2>/dev/null | wc -l) backups=$(find "$F/home/.claude/backups" -type f 2>/dev/null | wc -l)" | tee -a "$RUN/hh.log"
done
# ---- W8a: VM destroyed mid-install (n=2), then recovery ----
for n in 1 2; do
  F="$RUN/f/w8a-$n"; mkdir -p "$F"
  vlaunch W8a-$n "$F" $W "$(mkstep share /workspace 9p w8a-$n w8a.sh | sed 's/__K__/20/')"
  echo "W8A host after: bin_pi=$([ -e "$F/home/.npm-global/bin/pi" ] && echo present || echo absent) files=$(find "$F/home" -type f | wc -l)" | tee -a "$RUN/hh.log"
  vlaunch W8a-$n-rec "$F" $W "$(mkstep share /workspace 9p w8a-$n w8r.sh)"
done
# ---- W8b: exec wall-clocked mid-install (n=1) ----
F="$RUN/f/w8b"; mkdir -p "$F"
vlaunch W8b "$F" 20000 "$(mkstep share /workspace 9p w8b w1.sh)"
vlaunch W8b-rec "$F" $W "$(mkstep share /workspace 9p w8b w8r.sh)"
# ---- W8c: proxd killed -9 mid-install (n=1) = the share dropped ----
F="$RUN/f/w8c"; mkdir -p "$F"
vlaunch W8c "$F" $W "$(mkstep share /workspace 9p w8c w1.sh)" &
lp=$!
sleep 25
echo "W8C before-kill vmms=$(my_vmms | wc -l) proxd=$(cat "$RUN/proxd.pid")" | tee -a "$RUN/hh.log"
my_vmms > "$RUN/w8c.vmms"
kill -9 "$(cat "$RUN/proxd.pid")"
sleep 5
echo "W8C after-kill vmms_alive=$(my_vmms | wc -l)" | tee -a "$RUN/hh.log"
wait $lp
daemon_start
sleep 5
echo "W8C after-restart vmms_alive=$(my_vmms | wc -l) recorded=$(awk '{print $1}' "$RUN/w8c.vmms" | tr '\n' ' ')" | tee -a "$RUN/hh.log"
for p in $(awk '{print $1}' "$RUN/w8c.vmms"); do kill -0 "$p" 2>/dev/null && echo "W8C SURVIVOR pid=$p" | tee -a "$RUN/hh.log"; done
grep -i "reconcile\|orphan" "$RUN/proxd.log" | tail -3 | tee -a "$RUN/hh.log"
echo "W8C host after: files=$(find "$F/home" -type f | wc -l)" | tee -a "$RUN/hh.log"
vlaunch W8c-rec "$F" $W "$(mkstep share /workspace 9p w8c w8r.sh)"
echo "EXTRA_DONE $(date -Is)" | tee -a "$RUN/hh.log"
