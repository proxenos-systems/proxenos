#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# G7 — the failure line an agent reads. Runs INSIDE a guest (the AVF guest,
# the container guest), where node is in the image: hold-agent serves the
# public key of a GitHub-registered key under a rewritten comment and refuses
# every sign, then the guest's own OpenSSH client runs `userauth` against
# GitHub (the server answers PK_OK for the public key, so the client asks the
# agent to sign and prints the refusal) and `ssh-keygen -Y sign`. Both comment
# variants of the PRD (P6-7; Q06/R2-Q11's possibility wording). No private key
# is ever in the guest.
#
#   g7.sh <dir holding hold-agent.mjs> <authorized_keys-format pubkey file> [ssh target]
set -u
exec 2>&1   # one stream, so each failure line sits under its own step

dir=${1:?dir with hold-agent.mjs}
pub=${2:?pubkey file}
target=${3:-git@github.com}
work=$(mktemp -d)
cd "$work" || exit 1
cp "$pub" key.pub
echo "spike payload" >payload

echo "# G7 in $(uname -srm); $(ssh -V 2>&1); node $(node --version)"
echo "# ssh_config the guest resolves for $target:"
ssh -G "$target" 2>/dev/null | grep -E '^(hostname|port|user|proxycommand|identityagent|identitiesonly|loglevel) '
for variant in need unavailable; do
    case $variant in
    need) comment="proxenos: some uses may need human approval; why: /run/proxenos/agent-refusal" ;;
    unavailable) comment="proxenos: some uses may not be available to this sandbox; why: /run/proxenos/agent-refusal" ;;
    esac
    HOLD_AGENT_LISTEN=a.sock HOLD_AGENT_PUBKEYS=key.pub HOLD_AGENT_COMMENT="$comment" HOLD_AGENT_REFUSE=1 \
        HOLD_AGENT_LOG="agent-$variant.log" node "$dir/hold-agent.mjs" &
    pid=$!
    while [ ! -S a.sock ]; do sleep 0.1; done
    echo "## variant=$variant: userauth ($target)"
    ssh -o IdentityAgent=a.sock -o BatchMode=yes -o ConnectTimeout=20 -T "$target"
    echo "## exit $?"
    echo "## variant=$variant: userauth, git ls-remote"
    GIT_SSH_COMMAND="ssh -o IdentityAgent=a.sock -o BatchMode=yes -o ConnectTimeout=20" \
        git ls-remote "$target:proxenos-systems/proxenos.git" HEAD
    echo "## exit $?"
    echo "## variant=$variant: ssh-keygen -Y sign"
    SSH_AUTH_SOCK=a.sock ssh-keygen -Y sign -f key.pub -n git payload
    echo "## exit $?"
    kill "$pid"
    wait "$pid" 2>/dev/null
    echo "## hold-agent log ($variant)"
    cat "agent-$variant.log"
done
