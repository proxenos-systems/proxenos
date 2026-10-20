#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# X1.3 re-run (feas's was contaminated by a stray kept-for-inspection UVM): proxd killed with its UVM alive.
export RUN=C:/Users/Public/proxenos-hi/runs/x1b
source C:/Users/Public/proxenos-hi/runs/m/runner-hcs.sh
echo 2.1.303 > "$RUN/cc.pin"; CC=2.1.303
note() { echo "$*" | tee -a "$RUN/hh.log"; }
withd() { local D=$1; local CTL=$RUN/ctl.$1; shift; "$@"; }
aclvm() { icacls "$(win "$(img_path)")" 2>&1 | tr -d '\r' | grep -c 'NT VIRTUAL MACHINE' ; }
note "X1B start $(date -Is) vmwp=$(vm_count)"
withd 1 daemon_start; withd 2 daemon_start
P1=$(withd 1 pi_id); P2=$(withd 2 pi_id); note "X1B pi_ids d1=$P1 d2=$P2"
img_retire x1b-pre; withd 1 arm_cfg img; withd 2 arm_cfg img
withd 1 vlaunch X1B-mk "$P1" "" 120000 "$(mkstep img /harness ext4 x1b w5.sh)"
note "X1B acl_vm_aces_start=$(aclvm)"
( withd 1 vlaunch X1.3b-hold "$P1" "" 180000 "$(mkstep img /harness ext4 x1.3b); hh w=held_start; sleep 90; hh w=held_end" ) & h=$!
sleep 35
note "X1.3b before_kill vmwp=$(vm_count) aces=$(aclvm)"
withd 1 daemon_stop; note "X1.3b d1_killed vmwp=$(vm_count) aces=$(aclvm)"
withd 2 vlaunch X1.3b-second "$P2" "" 120000 "$(mkstep img /harness ext4 x1.3b2 w5.sh)"
wait $h
note "X1.3b after_hold_client_exit vmwp=$(vm_count)"
withd 1 daemon_start; grep -a 'reconcile complete' "$RUN/proxd.1.log" | tail -1 | sed 's/\x1b\[[0-9;]*m//g' | LC_ALL=C cut -c1-300 | tee -a "$RUN/hh.log"
note "X1.3b after_reconcile vmwp=$(vm_count) aces=$(aclvm)"
withd 2 vlaunch X1.3b-after-reconcile "$P2" "" 120000 "$(mkstep img /harness ext4 x1.3c2 w5.sh)"
note "X1B acl_vm_aces_end=$(aclvm)"
withd 1 daemon_stop; withd 2 daemon_stop
note "X1B_DONE $(date -Is)"
