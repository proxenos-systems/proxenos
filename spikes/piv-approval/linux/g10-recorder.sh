#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# G10's recorder: a g10-snapshot.sh reading every 15 s, appended to <log>.
# Run as an ENABLED user unit (linger is on at odin), so it reads the states
# no SSH session can: logged out, and after a reboot before any login. The
# unit (installed by the operator; removed at the end of the day):
#
#   ~/.config/systemd/user/piv-spike-g10.service
#     [Unit]
#     Description=gortyn/7.0 spike G10 recorder (throwaway)
#     [Service]
#     ExecStart=%h/piv-spike-src/spikes/piv-approval/linux/g10-recorder.sh %h/piv-spike-g10.log
#     [Install]
#     WantedBy=default.target
#
#   g10-recorder.sh <log> [interval-s]
set -u
log=${1:?log}
every=${2:-15}
here=$(cd "$(dirname "$0")" && pwd)
while :; do
    "$here/g10-snapshot.sh" >>"$log" 2>&1
    sleep "$every"
done
