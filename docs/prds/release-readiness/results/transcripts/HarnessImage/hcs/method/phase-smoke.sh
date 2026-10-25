#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Smoke: one launch per arm (fs check + W5), a fresh image. Proves runner, arms and detach.
export RUN=C:/Users/Public/proxenos-hi/runs/smoke6
source C:/Users/Public/proxenos-hi/runs/m/runner-hcs.sh
echo 2.1.303 > "$RUN/cc.pin"; CC=2.1.303
echo "SMOKE start $(date -Is) whoami=$(whoami) admin=$(net session >/dev/null 2>&1 && echo yes || echo no)" | tee -a "$RUN/hh.log"
daemon_start; ensure_native
for arm in nvm native img; do
  [ $arm = img ] && img_retire smoke-pre
  arm_cfg $arm
  alaunch $arm "S-$arm" 300000 "$(mkstep $arm /harness $(arm_fs $arm) 0 w5.sh)"
  [ $arm = img ] && imgsz S-img
done
echo "SMOKE_DONE $(date -Is)" | tee -a "$RUN/hh.log"
