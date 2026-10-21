#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# F-7 launch set (unelevated): run under each helper identity; $1 = the case tag (ls | va | vag | restored).
# create/start/HvSocket+exec/shutdown (NVM), the image attach (IMG .vhdx rw), M5 (the SYSTEM-only file rw).
TAG=$1
export RUN=C:/Users/Public/proxenos-hi/runs/f7b-$TAG
source C:/Users/Public/proxenos-hi/runs/m/runner-hcs.sh
echo 2.1.303 > "$RUN/cc.pin"; CC=2.1.303
note() { echo "$*" | tee -a "$RUN/hh.log"; }
note "F7 $TAG start $(date -Is) admin=$(net session >/dev/null 2>&1 && echo yes || echo no)"
daemon_start
arm_cfg nvm
vlaunch F7-$TAG-nvm "$(pi_id)" "" 120000 "$(mkstep nvm /harness tmpfs f7 w5.sh)"
img_retire "f7-$TAG-pre"; arm_cfg img
vlaunch F7-$TAG-img "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 f7 w5.sh)"
ctl mode=on "image=$(win C:/Users/Public/proxenos-hi/img/m5/sysonly.vhdx)" dev=/dev/sdb create=never open=off lock=off ace=none format=new
vlaunch F7-$TAG-m5 "$(pi_id)" "" 120000 "$(mkstep img /harness ext4 m5 w5.sh)"
arm_cfg nvm
grep -a 'helper create\|helper start\|internal sandbox error' "$RUN/proxd.1.log" | sed 's/\x1b\[[0-9;]*m//g' | cut -c1-600 | tee -a "$RUN/hh.log"
daemon_stop
note "F7 $TAG done $(date -Is)"
