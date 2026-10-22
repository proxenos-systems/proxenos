# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# W3s: each seeded recipe's setup, verbatim except the claude-code pin, on THIS home (persisted or empty).
t0=$(now); npm install -g "@anthropic-ai/claude-code@$CC" >"$HOME/w3s.cc.log" 2>&1; rc=$?; t1=$(now)
hh w=w3s_setup_cc ms=$(ms $t0 $t1) rc=$rc
t0=$(now)
( set -e; mkdir -p "$HOME/.pi/agent"
  node -e 'const fs=require("fs");fs.writeFileSync(process.env.HOME+"/.pi/agent/models.json",JSON.stringify({providers:{proxenos:{baseUrl:process.env.OPENAI_BASE_URL||"",models:[{id:process.env.OPENAI_MODEL||"proxenos/default"}]}}}))'
  npm install -g --ignore-scripts "@earendil-works/pi-coding-agent@$PI" ) >"$HOME/w3s.pi.log" 2>&1; rc=$?; t1=$(now)
hh w=w3s_setup_pi ms=$(ms $t0 $t1) rc=$rc
