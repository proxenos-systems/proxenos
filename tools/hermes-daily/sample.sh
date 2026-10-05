#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Host-side sampler for the Hermes daily prove-out. Every INTERVAL seconds it
# writes one JSON line: odin's vLLM gauges (read over a short mesh-SSH call,
# never a held session), proxd CPU/RSS on both seats, the AVF VM process's
# CPU/RSS summed over live VMs (the guest's load as the host sees it), and the
# cumulative mesh conn_registered/conn_closed counts between the two seats
# since start.
#
#   sample.sh <out.jsonl> [interval_s]        runs until killed
#
# Env: ODIN (ssh alias, default odin-dev), MAC_LOG (mac-dev proxd log),
# ODIN_PEER / MAC_PEER (peer-id prefixes as each seat logs the other).
set -eu
OUT=$1; INTERVAL=${2:-10}
ODIN=${ODIN:-odin-dev}
MAC_LOG=${MAC_LOG:-$HOME/.proxenos/selfhost/logs/proxd.out.log}
ODIN_PEER=${ODIN_PEER:-718e2d6d}
MAC_PEER=${MAC_PEER:-7f48a6fe}
SSH=(ssh -o BatchMode=yes -o ConnectTimeout=20 -o ServerAliveInterval=5 -o ServerAliveCountMax=3 "$ODIN")
START_LINE=$(( $(wc -l <"$MAC_LOG") + 1 ))
START_UTC=$(date -u '+%Y-%m-%d %H:%M:%S UTC')
strip() { sed -E 's/\x1b\[[0-9;]*m//g'; }

while :; do
  t=$(date -u +%FT%TZ)
  mac_ps=$(ps -o %cpu=,rss= -p "$(pgrep -f selfhost/bin/current | head -1)" 2>/dev/null | xargs || true)
  vm_ps=$(ps -axo %cpu=,rss=,comm= | awk '/Virtualization.VirtualMachine$/ {c+=$1; r+=$2; n++} END {printf "%.1f %d %d", c, r, n}')
  mac_conn=$(tail -n +"$START_LINE" "$MAC_LOG" | strip | grep -E "conn_(registered|closed)" | grep "peer=$ODIN_PEER" \
    | grep -c conn_registered || true),$(tail -n +"$START_LINE" "$MAC_LOG" | strip | grep conn_closed | grep -c "peer=$ODIN_PEER" || true)
  odin=$("${SSH[@]}" "
    m=\$(curl -fsS -m 5 http://127.0.0.1:8004/metrics | grep -E '^vllm:(num_requests_running|num_requests_waiting|kv_cache_usage_perc|num_preemptions_total|generation_tokens_total|prompt_tokens_total|prefix_cache_hits_total|prefix_cache_queries_total)\\{' | sed -E 's/\\{[^}]*\\}//' | awk '{printf \"%s=%s;\", \$1, \$2}')
    p=\$(systemctl --user show -p MainPID --value proxenos-dogfood); ps=\$(ps -o %cpu=,rss= -p \$p | xargs)
    j=\$(journalctl --user -u proxenos-dogfood --since '$START_UTC' --no-pager -o cat | sed -E 's/\\x1b\\[[0-9;]*m//g' | grep -E 'conn_(registered|closed)' | grep 'peer=$MAC_PEER')
    r=\$(printf '%s\n' \"\$j\" | grep -c conn_registered); c=\$(printf '%s\n' \"\$j\" | grep -c conn_closed)
    echo \"\$m|\$ps|\$r,\$c\"" 2>/dev/null || echo "ssh_failed||")
  printf '{"t":"%s","vllm":"%s","odin_cpu_rss":"%s","odin_conn_reg_closed":"%s","mac_cpu_rss":"%s","vm_cpu_rss_n":"%s","mac_conn_reg_closed":"%s"}\n' \
    "$t" "${odin%%|*}" "$(echo "$odin" | cut -d'|' -f2)" "${odin##*|}" "$mac_ps" "$vm_ps" "$mac_conn" >>"$OUT"
  sleep "$INTERVAL"
done
