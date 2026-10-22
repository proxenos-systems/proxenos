#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# go.sh PHASE ETA: run phase-PHASE.sh under fleet-lock, detached; output -> runs/r1/PHASE.log, done-marker PHASE.done
cd "$HOME/fleet/nativevm-hh"
setsid nohup bash -c "./fleet-lock.sh --eta $2 --name nativevm-harness-home -- ./phase-$1.sh > runs/r1/$1.log 2>&1; echo rc=\$? > runs/r1/$1.done" < /dev/null > /dev/null 2>&1 &
echo launched $1
