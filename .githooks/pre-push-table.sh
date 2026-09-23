#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The pre-push hook's evidence lane, as a hermetic table: a throwaway repo,
# a FAKE `tools/evidence/evidence.mjs` whose verdict is a file in the tree it
# runs in, and the hook fed the stdin git would feed it. No network, no real
# records, no gate.
#
#   bash .githooks/pre-push-table.sh
#
# Rows (gortyn/4.6 review F-48, F-49):
#   1. the pushed commit is bad, the dirty working tree is good  → blocked
#   2. the pushed commit is good, the dirty working tree is bad  → passes
#   3. `git push origin other` from a good HEAD, `other` bad       → blocked
#   5. two refs in one push, the second tip bad                  → blocked
#   4. a changed-path list far past the pipe buffer, the evidence
#      path first, the pushed commit bad                           → blocked
#      (the lane must not be skipped by a SIGPIPE'd `printf | grep -q`)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
hook="$here/pre-push"
command -v node >/dev/null || { echo "pre-push-table: needs node" >&2; exit 2; }

root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT
repo="$root/repo"
# Nothing from the invoking repository or the user's config may leak in.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
g() { git -C "$repo" -c user.name=t -c user.email=t@t -c commit.gpgsign=false "$@"; }

mkdir -p "$repo/tools/evidence" "$repo/docs/prds/t/results"
git init -q -b main "$repo"
cat >"$repo/tools/evidence/evidence.mjs" <<'EOF'
import { readFileSync } from "node:fs";
process.exit(Number(readFileSync("verdict", "utf8").trim()));
EOF
echo 0 >"$repo/verdict"
g add -A && g commit -qm base
base="$(g rev-parse HEAD)"

commit_with() { # $1 verdict, $2 record file name → prints the new sha
  echo "$1" >"$repo/verdict"
  echo "{}" >"$repo/docs/prds/t/results/$2"
  g add -A && g commit -qm "$2" && g rev-parse HEAD
}

run_hook() { # $@ the pushed refs' tip shas, one stdin line each → the hook's exit status
  local rc=0 sha lines=""
  for sha in "$@"; do lines+="refs/heads/x $sha refs/heads/x $base"$'\n'; done
  (cd "$repo" && printf '%s' "$lines" | bash "$hook" origin unused >"$root/out" 2>&1) || rc=$?
  echo "$rc"
}

fail=0
row() { # $1 label, $2 want, $3 got
  if [[ "$2" == "$3" ]]; then echo "ok   $1"; else echo "FAIL $1: want exit $2, got $3"; sed 's/^/     | /' "$root/out"; fail=1; fi
}

# 1. The pushed commit is bad; the working tree is dirty and good.
bad="$(commit_with 1 r1.jsonl)"
echo 0 >"$repo/verdict"
row "1 pushed commit bad, dirty tree good → blocked" 1 "$(run_hook "$bad")"

# 2. The pushed commit is good; the working tree is dirty and bad.
good="$(commit_with 0 r2.jsonl)"
echo 1 >"$repo/verdict"
row "2 pushed commit good, dirty tree bad → passes" 0 "$(run_hook "$good")"
g checkout -q -- verdict

# 3. `git push origin other` from a clean, good HEAD.
g checkout -q -b other
other="$(commit_with 1 r3.jsonl)"
g checkout -q main
row "3 push of another branch that is bad, HEAD good → blocked" 1 "$(run_hook "$other")"

# 5. Two refs in one push: a good tip first, a bad one second — every
#    pushed ref's tip is checked, not only the first.
row "5 two refs pushed, the SECOND tip bad → blocked" 1 "$(run_hook "$good" "$other")"

# 4. ~200 KB of changed paths, the evidence record sorting first.
mkdir -p "$repo/zz"
for i in $(seq 1 3000); do : >"$repo/zz/an-unrelated-file-with-a-long-enough-name-to-fill-the-pipe-$i"; done
wide="$(commit_with 1 r4.jsonl)"
g checkout -q -- verdict 2>/dev/null || true
echo 0 >"$repo/verdict"
row "4 a changed list past the pipe buffer, commit bad → blocked" 1 "$(run_hook "$wide")"

# Nothing left behind: every temporary worktree was removed.
[[ "$(g worktree list | wc -l | tr -d ' ')" == 1 ]] || { echo "FAIL a temporary worktree was left registered"; g worktree list; fail=1; }

((fail == 0)) && echo "pre-push-table: OK (5 rows)"
exit "$fail"
