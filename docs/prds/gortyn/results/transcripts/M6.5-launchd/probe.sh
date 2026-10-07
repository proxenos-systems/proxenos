#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/6.5 close, clause 2: launchd's stop grace and its bootout forms,
# measured with throwaway LaunchAgents in this user's GUI domain. Each probe
# agent ignores SIGTERM (the disposition survives exec), writes its pid once
# its trap is set, and is ended only by launchd's SIGKILL. Read-only toward
# every other job: the one live service is only `launchctl print`ed.
#
#   probe.sh <scratch dir for the probe plists> | tee probe.log
set -u
work="$1"; mkdir -p "$work"
uid="$(id -u)"; dom="gui/$uid"
now() { python3 -c 'import time; print(f"{time.time():.3f}")'; }
since() { python3 -c "import time; print(f'{time.time() - $1:.3f}')"; }

# probe <name> <ExitTimeOut or "none">: writes the plist, bootstraps it, waits
# for the trap, and sets LABEL, SVC, PLIST, PID.
probe() {
  LABEL="systems.proxenos.s2probe.$1.$$"; SVC="$dom/$LABEL"; PLIST="$work/$LABEL.plist"
  local ready="$work/$LABEL.ready" et=""
  [ "$2" != none ] && et="<key>ExitTimeOut</key><integer>$2</integer>"
  cat >"$PLIST" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Label</key><string>$LABEL</string>$et
<key>ProgramArguments</key><array><string>/bin/sh</string><string>-c</string><string>trap "" TERM; echo \$\$ > '$ready'; while :; do sleep 1; done</string></array>
<key>RunAtLoad</key><true/><key>KeepAlive</key><true/></dict></plist>
P
  launchctl bootstrap "$dom" "$PLIST" || { echo "bootstrap of $LABEL failed"; exit 1; }
  for _ in $(seq 100); do [ -s "$ready" ] && break; sleep 0.05; done
  PID="$(cat "$ready")"
}
# gone_after <t0>: polls until the service is unloaded; prints the elapsed time.
gone_after() {
  while launchctl print "$SVC" >/dev/null 2>&1; do sleep 0.01; done
  since "$1"
}
state() {
  local l a
  launchctl print "$SVC" >/dev/null 2>&1 && l=loaded || l=unloaded
  kill -0 "$PID" 2>/dev/null && a=alive || a=dead
  echo "$l, old pid $a"
}
cleanup() { launchctl bootout "$SVC" >/dev/null 2>&1; gone_after "$(now)" >/dev/null; }

echo "# probe start $(date -u +%FT%TZ) $(sw_vers -productVersion) ($(sw_vers -buildVersion))"
echo "## A. the live dogfood service's grace (read-only)"
launchctl print "$dom/systems.proxenos.dogfood" 2>&1 | grep -E 'exit timeout' || echo "(not loaded here)"

for et in none 12; do
  echo "## B. the grace, ExitTimeOut $et: a service-target bootout, then the unload"
  probe "grace-$et" "$et"; t0="$(now)"
  launchctl bootout "$SVC"; echo "bootout rc=$? returned at $(since "$t0") s; then: $(state)"
  echo "unloaded at $(gone_after "$t0") s after the bootout"
done

echo "## C. the two bootout forms (ExitTimeOut 4)"
probe path 4; t0="$(now)"
launchctl bootout "$dom" "$PLIST"; echo "path form: rc=$? returned at $(since "$t0") s; then: $(state)"
launchctl bootstrap "$dom" "$PLIST" 2>&1; echo "bootstrap straight after: rc=$?"; cleanup
probe target 4; t0="$(now)"
launchctl bootout "$SVC"; echo "target form: rc=$? returned at $(since "$t0") s; then: $(state)"
launchctl bootstrap "$dom" "$PLIST" 2>&1; echo "bootstrap straight after: rc=$?"
echo "unloaded at $(gone_after "$t0") s; then a bootstrap: $(launchctl bootstrap "$dom" "$PLIST" 2>&1; echo rc=$?)"; cleanup
probe mixed 4; t0="$(now)"
launchctl bootout "$SVC"; echo "target form first: returned at $(since "$t0") s"
launchctl bootout "$dom" "$PLIST"; echo "then the path form: rc=$? returned at $(since "$t0") s; then: $(state)"
launchctl bootstrap "$dom" "$PLIST" 2>&1; echo "bootstrap straight after: rc=$?"; cleanup

echo "## D. kickstart -k (ExitTimeOut 4)"
probe kick 4; old="$PID"; t0="$(now)"
launchctl kickstart -k "$SVC"; echo "kickstart -k rc=$? returned at $(since "$t0") s; old pid $(kill -0 "$old" 2>/dev/null && echo alive || echo dead)"
sleep 0.5; echo "now: $(launchctl print "$SVC" | grep -E '^\s*pid =' | tr -s ' ')"; cleanup

echo "## E. the path form at ExitTimeOut 50 (the shipped value)"
probe path50 50; t0="$(now)"
launchctl bootout "$dom" "$PLIST"; echo "path form: rc=$? returned at $(since "$t0") s; then: $(state)"
launchctl bootstrap "$dom" "$PLIST" 2>&1; echo "bootstrap straight after: rc=$?"; cleanup
echo "# probe end $(date -u +%FT%TZ)"
