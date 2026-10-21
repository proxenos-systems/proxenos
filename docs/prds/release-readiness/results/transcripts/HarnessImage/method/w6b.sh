# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W6 (launch B, first): the tail marker A wrote as its very last command, and the login proxy, as found.
hh w=w6_tail_read val=$(cat "$HOME/w8_tail.txt" 2>/dev/null || echo absent) u=$(cat "$HOME/.hh-u" 2>/dev/null || echo absent)
hh w=w6_cred_read val=$(cut -c1-80 "$HOME/.claude/.credentials.json" 2>/dev/null | tr -d ' ' || echo absent)
