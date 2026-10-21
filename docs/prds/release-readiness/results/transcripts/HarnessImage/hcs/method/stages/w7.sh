# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W7 one relaunch-shaped session: the recipe setups, both CLIs start, a claude -p, a little session I/O.
chk claude; chk pi
claude --version >/dev/null 2>&1; pi --version >/dev/null 2>&1
ANTHROPIC_API_KEY=not-a-secret ANTHROPIC_BASE_URL=http://127.0.0.1:9 timeout 30 claude -p hi >/dev/null 2>&1
node -e 'const fs=require("fs");for(let i=0;i<100;i++)fs.appendFileSync(process.env.HOME+"/.claude/projects/hh/session.jsonl",JSON.stringify({i})+"\n")'
