#!/usr/bin/env bash
# run-legs.sh — drive every client leg the survey covers on this host, each
# through its own tap so per-leg totals are separable.
#
# Prerequisite: scripts/rig.sh start.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
rt="$here/rt"
leg="$here/scripts/leg.sh"
# shellcheck disable=SC1091
source "$rt/env.sh"

client_version="$(ssh -V 2>&1 | cut -d, -f1)"
echo "=== native client: $client_version"

work="$rt/work"
rm -rf "$work"; mkdir -p "$work"

# 1. interactive-style ssh: one exec channel, one signature.
"$leg" "ssh|$client_version" sh -c '
  ssh -F "$SURVEY_SSH_CONFIG" -T survey "echo REMOTE_OK" >/dev/null'

# 2. scp — a second binary over the same transport.
echo payload > "$work/upload.txt"
"$leg" "scp|$client_version" sh -c "
  scp -F \"\$SURVEY_SSH_CONFIG\" -q $work/upload.txt survey:$work/uploaded.txt"

# 3. sftp — the subsystem path.
"$leg" "sftp|$client_version" sh -c "
  echo bye | sftp -F \"\$SURVEY_SSH_CONFIG\" -q survey >/dev/null"

# 4. rsync over ssh — the fleet's own workhorse (tools/fleet uses it).
if command -v rsync >/dev/null; then
  "$leg" "rsync|$client_version" sh -c "
    rsync -e \"ssh -F \$SURVEY_SSH_CONFIG\" -q $work/upload.txt survey:$work/rsynced.txt"
else
  echo "--- leg: rsync skipped (not installed)"
fi

# 5. git over ssh — clone and push against a bare repo reached through sshd.
git init -q --bare "$work/origin.git"
git init -q "$work/repo"
git -C "$work/repo" -c user.email=survey@example.invalid -c user.name=survey \
  commit -q --allow-empty -m "survey base"
"$leg" "git-push|$client_version" sh -c "
  export GIT_SSH_COMMAND=\"ssh -F \$SURVEY_SSH_CONFIG\"
  git -C $work/repo push -q ssh://survey$work/origin.git HEAD:refs/heads/main"
"$leg" "git-clone|$client_version" sh -c "
  export GIT_SSH_COMMAND=\"ssh -F \$SURVEY_SSH_CONFIG\"
  git clone -q ssh://survey$work/origin.git $work/clone"

# 6. SSHSIG — git commit signing, which never opens an SSH connection at all.
#    The signature is an SSHSIG blob in the `git` namespace, so no session
#    exists to bind to. This leg is the control case for the binding question.
"$leg" "git-sshsig|$client_version" sh -c "
  git -C $work/repo \
    -c user.email=survey@example.invalid -c user.name=survey \
    -c gpg.format=ssh -c user.signingkey=$rt/id_survey.pub \
    commit -q --allow-empty -S -m 'survey signed' "

echo "=== native legs complete"
