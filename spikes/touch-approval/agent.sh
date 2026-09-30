#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Load or unload the spike's OWN LaunchAgent. The label is never the app's
# (`systems.proxenos.daemon`) or selfhost's (`systems.proxenos.dogfood`):
# bootstrapping either would replace the live daemon. The plist mirrors the
# dogfood plist's shape — RunAtLoad, KeepAlive, ProcessType=Background, log
# paths — and lives beside the spool, not in ~/Library/LaunchAgents, so
# nothing survives a logout.
#
#   agent.sh load <parent-binary> <spool-dir>
#   agent.sh unload
#   agent.sh status
set -eu

label=systems.proxenos.approval-spike
domain="gui/$(id -u)"

case "${1:-}" in
load)
    parent=${2:?parent binary}
    spool=${3:?spool dir}
    mkdir -p "$spool"
    plist="$spool/$label.plist"
    cat >"$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>$label</string>
    <key>ProgramArguments</key>
    <array>
        <string>$parent</string>
        <string>$spool</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>ProcessType</key>
    <string>Background</string>
    <key>StandardOutPath</key>
    <string>$spool/parent.out.log</string>
    <key>StandardErrorPath</key>
    <string>$spool/parent.err.log</string>
</dict>
</plist>
PLIST
    launchctl bootout "$domain/$label" 2>/dev/null || true
    launchctl bootstrap "$domain" "$plist"
    sleep 1
    launchctl print "$domain/$label" | grep -E '^\s*(state|pid|program|type|spawn type|process type) ' || true
    ;;
unload)
    launchctl bootout "$domain/$label"
    ;;
status)
    launchctl print "$domain/$label" | grep -E '^\s*(state|pid|program|type|spawn type|process type) ' || echo "not loaded"
    ;;
*)
    echo "usage: agent.sh load <parent-binary> <spool-dir> | unload | status" >&2
    exit 64
    ;;
esac
