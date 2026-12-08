#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# scripts/checks.sh: the checks a commit, a push and a post need, as one
# command. The engine is scripts/checks.py; its header has every stage, row and
# exit code.
#
#   scripts/checks.sh staged --msg FILE        before `git commit` (the commit-msg hook runs it)
#   scripts/checks.sh commit [--sha SHA]       right after `git commit`
#   scripts/checks.sh range [--head SHA]       the PR's commits, on a merge with its base
#   scripts/checks.sh post --pr N --file F --accepted-sha256 H --head SHA [--post]
#   scripts/checks.sh --test                   every tool's hermetic self-test and the hook's table
#   scripts/checks.sh --self-test              plants on throwaway clones of this repository
#
# Tracked bytes are reviewed bytes, so nothing here is pinned by hash.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
command -v python3 >/dev/null 2>&1 || { echo "checks.sh: no python3 on PATH" >&2; exit 2; }

if [ "${1:-}" = "--test" ]; then
  fails=0
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/checks-sh-test.XXXXXX") || exit 2
  trap 'rm -rf "$tmp"' EXIT
  step() { # label, then the command
    local label=$1; shift
    if "$@" >"$tmp/out" 2>&1; then
      echo "PASS  $label: $(tail -1 "$tmp/out")"
    else
      echo "FAIL  $label"; sed 's/^/      | /' "$tmp/out"; fails=1
    fi
  }
  step "check-change-text.py --self-test" python3 -I "$here/check-change-text.py" --self-test --out "$tmp/cct"
  step "check-commit.sh --self-test" bash "$here/check-commit.sh" --self-test
  step "check-disclosure.py --test" python3 -I "$here/check-disclosure.py" --test
  step "checks.py --test" python3 -I "$here/checks.py" --test
  step "commit-msg-table.sh" bash "$here/../.githooks/commit-msg-table.sh"
  [ $fails -eq 0 ] && echo "checks.sh --test: PASS" || echo "checks.sh --test: FAIL"
  exit $fails
fi
exec python3 -I "$here/checks.py" "$@"
