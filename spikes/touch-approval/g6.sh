#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# G6 — hold tolerance. Hold every `userauth` sign for <secs> in hold-agent,
# then REFUSE it (or, with FORWARD=1, forward it to the real agent), and
# record whether the server was still there: a server that held answers the
# next auth step ("Permission denied (publickey)" after the refusal, or a
# login with FORWARD=1); one that dropped is a closed transport, and
# pipe-relay's `server_eof` says exactly when.
#
#   g6.sh <run-dir> github|github-push|odin|fulla|sshsig <secs>   (odin, fulla: over the mesh)
#
# env: FORWARD=1        forward the held sign upstream (the operator approves it there)
#      UPSTREAM         the real agent (default $SSH_AUTH_SOCK)
set -u

here=$(cd "$(dirname "$0")" && pwd)
root=${1:?run dir}
target=${2:?target}
secs=${3:?secs}
mode=$([ "${FORWARD:-0}" = 1 ] && echo forward || echo refuse)
run="$root/g6-$target-${secs}s-$mode"
mkdir -p "$run"
cd "$run" || exit 1
upstream=${UPSTREAM:-$SSH_AUTH_SOCK}
proxenos_ssh="$HOME/.proxenos/selfhost/bin/proxenos-ssh"
state="$HOME/.proxenos/selfhost/state"

HOLD_AGENT_LISTEN=agent.sock HOLD_AGENT_UPSTREAM="$upstream" HOLD_AGENT_HOLD_SECS="$secs" \
    HOLD_AGENT_REFUSE=$([ "$mode" = refuse ] && echo 1 || echo 0) HOLD_AGENT_LOG=agent.log \
    node "$here/hold-agent.mjs" &
agent_pid=$!
while [ ! -S agent.sock ]; do sleep 0.1; done

ssh_opts="-o IdentityAgent=agent.sock -o BatchMode=yes -o ConnectTimeout=20 -o PreferredAuthentications=publickey"
start=$(date +%s)
{
    echo "# G6 hold tolerance: target=$target hold=${secs}s mode=$mode"
    echo "# started $(date -u +%Y-%m-%dT%H:%M:%SZ) on $(hostname -s); $(ssh -V 2>&1)"
    case "$target" in
    github)
        set -x
        ssh $ssh_opts -o ProxyCommand="node $here/pipe-relay.mjs relay.log nc %h %p" -T git@github.com
        ;;
    github-push)
        # A dry run still authenticates to receive-pack; a refused sign can
        # never push, and a forwarded one is still a dry run. A bare repo with
        # one empty commit, so git never leaves the run dir (the relative
        # agent socket stays valid).
        git init -q --bare push.git
        tree=$(GIT_DIR=push.git git mktree </dev/null)
        commit=$(GIT_DIR=push.git git -c user.name=g6 -c user.email=g6@invalid commit-tree -m g6 "$tree")
        set -x
        GIT_DIR=push.git GIT_SSH_COMMAND="ssh $ssh_opts -o ProxyCommand='node $here/pipe-relay.mjs relay.log nc %h %p'" \
            git push --dry-run git@github.com:proxenos-systems/proxenos.git "$commit:refs/heads/g6-spike-never-pushed"
        ;;
    odin)
        set -x
        ssh $ssh_opts -o ProxyCommand="node $here/pipe-relay.mjs relay.log $proxenos_ssh --state-dir $state dial %h" \
            odin-dev true
        ;;
    fulla)
        # fulla's sshd is behind the mesh like every seat's (macOS sshd; odin's is Linux).
        set -x
        ssh $ssh_opts -o ProxyCommand="node $here/pipe-relay.mjs relay.log $proxenos_ssh --state-dir $state dial %h" \
            fulla-mesh true
        ;;
    sshsig)
        SSH_AUTH_SOCK=$upstream ssh-add -L | grep 'proxenos-signing' >signing.pub
        echo "spike payload" >payload
        set -x
        SSH_AUTH_SOCK=agent.sock ssh-keygen -Y sign -f signing.pub -n git payload
        ;;
    esac
    rc=$?
    set +x
    echo "# exit $rc after $(($(date +%s) - start))s"
} >transcript.txt 2>&1
kill "$agent_pid" 2>/dev/null
{
    echo "# hold-agent log"
    cat agent.log
    [ -f relay.log ] && { echo "# pipe-relay log"; cat relay.log; }
} >>transcript.txt
tail -n +1 transcript.txt | cut -c1-300
