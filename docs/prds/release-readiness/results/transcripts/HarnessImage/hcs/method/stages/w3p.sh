# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W3p: claude -p against a refusing base URL (exit latency + the files a real start writes; names only).
: > "$HOME/w3p.marker"
t0=$(now); ANTHROPIC_API_KEY=not-a-secret ANTHROPIC_BASE_URL=http://127.0.0.1:9 timeout 30 claude -p hi >"$HOME/w3p.out" 2>&1; rc=$?; t1=$(now)
hh w=w3p_claude_p_refused ms=$(ms $t0 $t1) rc=$rc
find "$HOME" -newer "$HOME/w3p.marker" ! -name 'w3*' -printf "HH_NEWFILE arm=$ARM %y %P\n" 2>/dev/null | grep -v '/\.npm/' | head -40
find "$HOME" -type s -printf "HH_SOCKET arm=$ARM %P\n" 2>/dev/null | head -5
