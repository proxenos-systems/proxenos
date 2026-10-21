# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W6 (launch A): write the non-secret login proxy + session state, then the manifest digest.
U=$(cat /proc/sys/kernel/random/uuid); echo "$U" > "$HOME/.hh-u"
mkdir -p "$HOME/.claude" "$HOME/.pi/agent" "$HOME/.claude/projects/hh"
( umask 077; printf '{"proxy":"NOT-A-SECRET-proxy-%s"}\n' "$U" > "$HOME/.claude/.credentials.json.tmp" )
mv -f "$HOME/.claude/.credentials.json.tmp" "$HOME/.claude/.credentials.json"
printf '{"providers":{"hh":{"marker":"%s"}}}\n' "$U" > "$HOME/.pi/agent/hh-models.json"
printf '{"type":"user","marker":"%s"}\n' "$U" >> "$HOME/.claude/projects/hh/session.jsonl"
mkdir "$HOME/.claude/hh.lock" && rmdir "$HOME/.claude/hh.lock"
ln -sfn ../.claude/.credentials.json "$HOME/.pi/cred-link"
hh w=w6_marker marker=$U
