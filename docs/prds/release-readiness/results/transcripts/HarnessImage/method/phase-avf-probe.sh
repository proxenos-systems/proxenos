#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# AVF probe: does VZ attach the image with our flock off; does VZ hold its own lock while running?
export RUN="$HOME/hi/avf/runs/probe"; mkdir -p "$RUN"; echo 2.1.303 > "$RUN/cc.pin"
source "$HOME/hi/avf/runner-avf.sh"
daemon_start
arm_cfg img lock=off
vlaunch P1-lockoff "" 180000 "$(mkstep img /harness ext4 p)
sleep 15; echo HH_P ok" &
lp=$!; sleep 10; echo "PROBE vz_lock_while_running=$(lockprobe "$(img_path)") vms=$(my_vms)" | tee -a "$RUN/hh.log"
wait $lp
echo "PROBE after_destroy=$(lockprobe "$(img_path)")" | tee -a "$RUN/hh.log"
grep -h "storage device\|splice_image" "$RUN/proxd.1.log" | sed 's/\x1b\[[0-9;]*m//g' | cut -c1-260 | tail -4
