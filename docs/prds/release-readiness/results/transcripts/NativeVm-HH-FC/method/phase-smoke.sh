#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Smoke: daemon up on my scratch, recipe ids, versions, both arms see the expected fs.
export RUN="$HOME/fleet/nativevm-hh/runs/r1"; mkdir -p "$RUN"
source "$HOME/fleet/nativevm-hh/runner.sh"
daemon_start
echo "socket: $(cat "$STATE/socket-path")"
TC recipe list | jq -c "(.recipes // .)[] | {name, id, kind: .kind_requested}" 2>&1 | head
echo "pi id: $(pi_id)"
grep -i "warn\|error" "$RUN/proxd.log" | head -20
CC=probe
F="$RUN/smoke-share"; mkdir -p "$F"
probe='echo "HH_PROBE node=$(node --version) npm=$(npm --version) cc_latest=$(npm view @anthropic-ai/claude-code version 2>&1 | tail -1) flock_fcntl=$(flock --help 2>&1 | grep -c -- --fcntl) perl=$(command -v perl) uid=$(id -u) nproc=$(nproc) mem=$(grep MemTotal /proc/meminfo)"'
vlaunch smoke_share "$F" 120000 "$(mkstep share /workspace 9p 0)
$probe
echo hello > \$HOME/smoke.txt; ls -la \$HOME"
ls -la "$F/home" ; stat -c "%U %a %n" "$F/home/smoke.txt"
vlaunch smoke_tmpfs "" 120000 "$(mkstep tmpfs /workspace tmpfs 0)
$probe"
vlaunch smoke_wrongfs "" 60000 "$(mkstep tmpfs /workspace 9p 0)
echo SHOULD_NOT_PRINT"
echo "my vmms after: $(my_vmms | wc -l)"
grep -ci "placement\|cgroup" "$RUN/proxd.log"; grep -i "cgroup\|placement\|slice" "$RUN/proxd.log" | head -8
