#!/bin/bash
# gortyn/6.5 quiet seat (§3, FB-Q44): LIST mac-dev's other audit producers — running sandboxes,
# launchd agents and scheduled jobs that launch sandboxes or open sessions, the dogfood loop's
# clients. Lists only; pausing any of them needs the operator's OK.
set -uo pipefail
. "$(dirname "$0")/lib.sh"
Q="$OPS/quiet-seat"; mkdir -p "$Q"
f="$Q/list-$(date -u +%Y%m%dT%H%M%SZ).txt"
{
  echo "# quiet-seat listing $(utc) (list only; nothing paused)"
  echo; echo "## running sandboxes (test-client sandbox list)"
  "$TC" --state-dir "$SD" sandbox list 2>&1 | jq -c '.[]? // .' 2>/dev/null || "$TC" --state-dir "$SD" sandbox list 2>&1
  echo; echo "## LaunchAgents (~/Library/LaunchAgents) and their launchctl state"
  for p in "$HOME"/Library/LaunchAgents/*.plist; do
    l=$(/usr/libexec/PlistBuddy -c 'Print :Label' "$p" 2>/dev/null)
    st=$(launchctl print "gui/$(id -u)/$l" 2>/dev/null | awk '$1=="state"{print $3; exit}')
    prog=$(/usr/libexec/PlistBuddy -c 'Print :ProgramArguments:0' "$p" 2>/dev/null || /usr/libexec/PlistBuddy -c 'Print :Program' "$p" 2>/dev/null)
    iv=$(/usr/libexec/PlistBuddy -c 'Print :StartInterval' "$p" 2>/dev/null || true)
    cal=$(/usr/libexec/PlistBuddy -c 'Print :StartCalendarInterval' "$p" 2>/dev/null | tr -s ' \n' ' ' || true)
    printf '%-48s state=%-12s prog=%s%s%s\n' "$l" "${st:-not-loaded}" "$prog" "${iv:+ StartInterval=$iv}" "${cal:+ Calendar=$cal}"
  done
  echo; echo "## crontab"; crontab -l 2>&1
  echo; echo "## processes that talk to proxd or launch sandboxes"
  ps -axo pid,ppid,lstart,command | grep -E 'proxenos|test-client|hermes|vllm|omlx|open-webui|claude( |$)|codex|draft-commit|offload' | grep -v -E 'grep -E|quiet-seat' | cut -c1-260
  echo; echo "## unix-socket peers of proxd (lsof)"
  pid=$(launchctl print "gui/$(id -u)/$LABEL" | awk '$1=="pid"{print $3; exit}')
  lsof -a -p "$pid" -U 2>/dev/null | tail -n +2 | wc -l | sed 's/^/proxd unix fds: /'
  echo; echo "## audit producers since the 23:31Z startup (session.opened by client_name; hourly)"
  bun "$RIG/harvest.mjs" newest > /dev/null
  "$TC" --state-dir "$SD" query-audit --kind session.opened --since 1260959 --limit 10000 2>/dev/null |
    jq -r '.[] | "\(.timestamp[0:13])Z \(.payload.client_name) \(.payload.client_version)"' | sort | uniq -c
  echo; echo "## sandbox/agent/grant/recipe activity since the 23:31Z startup (by kind)"
  "$TC" --state-dir "$SD" query-audit --since 1260959 --limit 10000 2>/dev/null |
    jq -r '.[] | select(.event_kind | test("^(sandbox|agent|grant|recipe|route|network|ssh|mesh)\\.")) | .event_kind' | sort | uniq -c
} > "$f" 2>&1
echo "$f"
