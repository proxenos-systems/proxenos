#!/usr/bin/env bash
set -u
cd /Users/dustin/workspace/proxenos/.claude/worktrees/bun-bump
export PROXENOS_LIVE_AVF_TESTS=1
date
git rev-parse HEAD
cargo nextest run --workspace --no-capture -E 'package(proxenos-daemon) & test(live_macos_happy_path_create_exec_destroy)' 2>&1
echo "exit=$?"
date
