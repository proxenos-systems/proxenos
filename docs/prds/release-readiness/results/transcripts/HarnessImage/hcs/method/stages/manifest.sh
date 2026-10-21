# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# Manifest of HOME (path type mode size link-target mtime) + sha256 of every regular file; .hh* scratch of the bench itself excluded.
MF="$HOME/w8.manifest.$$"   # in HOME (excluded by the w8 filter): the AVF guest has no writable /tmp
( cd "$HOME" && find . -printf '%P|%y|%m|%s|%l|%T@\n' | grep -v '^w3\|^w8\|^w3s\|^$' | LC_ALL=C sort ) > "$MF"
md=$(sha256sum "$MF" | cut -c1-16)
cd_=$( cd "$HOME" && find . -type f ! -name 'w3*' ! -name 'w8*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -c1-16)
hh w=__MW__ entries=$(wc -l < "$MF") meta=$md content=$cd_
[ -f "$HOME/.claude/.credentials.json" ] && hh w=__MW___cred mode=$(stat -c %a "$HOME/.claude/.credentials.json") link=$(readlink "$HOME/.pi/cred-link") marker=$(cut -c1-60 "$HOME/.claude/.credentials.json")
cp "$MF" "$R/hh-__MW__.txt"
