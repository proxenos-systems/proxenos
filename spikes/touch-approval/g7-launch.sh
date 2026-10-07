#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# G7 host side: run g7.sh inside a REAL guest. Registers a throwaway recipe
# whose only ssh destination is github.com:22 (no agent brokering, so nothing
# in the guest's ssh_config names an IdentityAgent), launches it with the
# spike's files in the workspace, and removes the recipe. The pattern is the
# gortyn/5 ops positive control's (transcripts/M5-ops-script-positive-control.txt).
#
#   g7-launch.sh <tag> <out-dir> <pubkey-file>              the local seat (mac-dev: the AVF guest)
#   REMOTE=odin-dev g7-launch.sh <tag> <out-dir> <pubkey>   a Linux seat over ssh (the container guest)
set -eu

here=$(cd "$(dirname "$0")" && pwd)
tag=${1:?tag}
out=${2:?out dir}
pub=${3:?pubkey file}
remote=${REMOTE:-}
name="g7-spike-$tag"
mkdir -p "$out"

if [ -z "$remote" ]; then
    base="$out/$name"
    mkdir -p "$base/ws" "$base/harness"
    cp "$here/hold-agent.mjs" "$here/g7.sh" "$base/ws/"
    cp "$pub" "$base/ws/key.pub"
    T="$HOME/.proxenos/selfhost/bin/test-client --state-dir $HOME/.proxenos/selfhost/state"
    run() { sh -c "$*"; }
else
    base="g7-spike/$name"
    ssh -o BatchMode=yes "$remote" "mkdir -p $base/ws $base/harness"
    scp -q -o BatchMode=yes "$here/hold-agent.mjs" "$here/g7.sh" "$remote:$base/ws/"
    scp -q -o BatchMode=yes "$pub" "$remote:$base/ws/key.pub"
    T='$HOME/.proxenos/selfhost/bin/test-client --state-dir $HOME/.proxenos/selfhost/state'
    run() { ssh -o BatchMode=yes "$remote" "$*"; }
    base="\$HOME/$base"
fi

{
    echo "# G7 on ${remote:-$(hostname -s)} — $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    rid=$(run "$T recipe register --name $name --ssh github.com" | sed -n 's/.*"id": *"\([^"]*\)".*/\1/p')
    echo "recipe $name = $rid"
    run "$T recipe launch $rid --workspace $base/ws --harness $base/harness --exec-wall-ms 300000 \
        --exec 'sh /workspace/g7.sh /workspace /workspace/key.pub'" >"$out/$name.json" || echo "launch exit=$?"
    node -e '
        const r = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
        console.log(`## sandbox ${r.launch?.sandbox_id} kind ${r.launch?.kind} destroyed ${r.destroyed}`);
        for (const s of r.steps ?? []) {
          console.log(`## step exit=${s.exit_code}: ${s.argv.at(-1)}`);
          process.stdout.write(Buffer.from(s.stdout_base64 ?? "", "base64").toString());
          process.stdout.write(Buffer.from(s.stderr_base64 ?? "", "base64").toString());
        }' "$out/$name.json"
    run "$T recipe remove $rid" >/dev/null && echo "recipe $rid removed"
} 2>&1 | tee "$out/$name.txt"
