#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Run ONE command as the spike's own LaunchAgent (G9: the helper spawned from a
# LaunchAgent-launched parent, as proxd spawns it). The label is the spike's,
# NEVER selfhost's `systems.proxenos.dogfood` or the app's
# `systems.proxenos.daemon` — bootstrapping either would replace the live
# daemon. The plist lives in the run dir, not ~/Library/LaunchAgents, so
# nothing survives; the job runs once (RunAtLoad, no KeepAlive) and is booted
# out when it exits.
#
#   mac/agent.sh run <run-dir> -- <argv…>
#   mac/agent.sh unload
set -eu
label=systems.proxenos.piv-spike
domain="gui/$(id -u)"
case "${1:-}" in
run)
    dir=${2:?run dir}
    shift 2
    [ "${1:-}" = "--" ] && shift
    mkdir -p "$dir"
    plist="$dir/$label.plist"
    {
        printf '<?xml version="1.0" encoding="UTF-8"?>\n'
        printf '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
        printf '<plist version="1.0"><dict>\n<key>Label</key><string>%s</string>\n<key>ProgramArguments</key><array>\n' "$label"
        for a in "$@"; do printf '<string>%s</string>\n' "$(printf '%s' "$a" | sed 's/&/\&amp;/g; s/</\&lt;/g')"; done
        printf '</array>\n<key>RunAtLoad</key><true/>\n<key>ProcessType</key><string>Background</string>\n'
        printf '<key>StandardOutPath</key><string>%s/agent.out.log</string>\n' "$dir"
        printf '<key>StandardErrorPath</key><string>%s/agent.err.log</string>\n</dict></plist>\n' "$dir"
    } >"$plist"
    launchctl bootout "$domain/$label" 2>/dev/null || true
    launchctl bootstrap "$domain" "$plist"
    launchctl print "$domain/$label" | grep -E '^\s*(state|pid|spawn type|process type) ' || true
    # Wait for the one run to START (launchd may still say `spawn scheduled`
    # right after bootstrap; `runs = 0` until it spawns) and then to END, then
    # remove the job — booting out a job that has not started kills its run.
    # A fresh ProcessType=Background agent can sit in `spawn = speculative`
    # (measured at gortyn/6.0, transcripts/M6.0-launchagent.txt): kickstart it
    # ONCE, and only while `runs = 0`, so a second run is never started.
    n=0 kicked=0
    while ! launchctl print "$domain/$label" 2>/dev/null | grep -qE '^\s*runs = [1-9]'; do
        n=$((n + 1)); [ "$n" -le 30 ] || { echo "agent: no run after 30 s" >&2; break; }
        if [ "$n" -ge 3 ] && [ "$kicked" = 0 ]; then
            echo "agent: runs = 0 after 3 s; kickstart once"
            launchctl kickstart "$domain/$label" || true
            kicked=1
        fi
        sleep 1
    done
    while launchctl print "$domain/$label" 2>/dev/null | grep -q 'state = running'; do sleep 1; done
    launchctl print "$domain/$label" 2>/dev/null | grep -E 'last exit code' || true
    launchctl bootout "$domain/$label" 2>/dev/null || true
    echo "agent: done; logs in $dir"
    ;;
unload)
    launchctl bootout "$domain/$label" 2>/dev/null || true
    ;;
*)
    echo "usage: agent.sh run <run-dir> -- <argv…> | unload" >&2
    exit 64
    ;;
esac
