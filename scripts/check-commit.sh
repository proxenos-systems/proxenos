#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# check-commit.sh: mechanical checks of one commit against what was approved.
# No network. Prints one PASS/FAIL line per check, then a RESULT line.
# Exit 0 only when every requested check passes. Every check is optional; a run
# that requests none is exit 2 (it would prove nothing). scripts/checks.sh's
# `commit` stage calls it.
#
# Usage:
#   scripts/check-commit.sh -C <repo-or-worktree> <commit> [checks...]
#   scripts/check-commit.sh --self-test
# Checks (each optional, repeatable where it makes sense):
#   --parent <sha>            the commit's only parent is <sha> (prefix ok, resolved);
#                             on a merge commit it FAILS and names --parents
#   --parents <sha> <sha>     a two-parent (merge) commit's parents are exactly these, in order
#   --against <N|rev>         the side the later --only and --diff-sha256 compare to:
#                             N = the commit's Nth parent (default 1), else any rev
#   --msg <file>              the commit message equals <file> (trailing newlines ignored)
#   --msg-sha256 <hex>        sha256 of <file> given by --msg equals <hex> (the approved file)
#   --signed                  git reports a good signature (%G? = G)
#   --only <path>             the commit changes exactly the listed paths against the
#                             --against side (repeat per path)
#   --diff-sha256 <hex>       sha256 of `git diff --no-color --no-ext-diff --binary <against> <commit>`
#   --file <path> <sha256>    the blob at <commit>:<path> has this sha256
#   --lines <path> <n>        the blob at <commit>:<path> has n lines
#   --branch <name>           <name> resolves to <commit> (local ref)
#   --remote <ref>            <ref> (e.g. origin/design/x) resolves to <commit> (no fetch)
#   --no-amend-of <sha>       <sha> is an ancestor of <commit> (a NEW commit, not an amend)
# A merge commit is checked with --parents, and with --only / --diff-sha256 once per side
# (`--against 1 --only … --against 2 --only …`); --against applies to the checks after it.
set -u

if [ "${1:-}" = "--self-test" ]; then
  self=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
  t=$(mktemp -d "${TMPDIR:-/tmp}/check-commit-selftest.XXXXXX") || exit 2
  trap 'rm -rf "$t"' EXIT
  gt() { git -C "$t/r" -c user.name=t -c user.email=t@t -c commit.gpgsign=false "$@"; }
  git init -q -b main "$t/r" || exit 2
  echo a >"$t/r/a.txt"; gt add -A; gt commit -qm base
  base=$(gt rev-parse HEAD)
  gt switch -q -c side; echo s >"$t/r/s.txt"; gt add -A; gt commit -qm side
  side=$(gt rev-parse HEAD)
  gt switch -q main; echo m >"$t/r/m.txt"; gt add -A; gt commit -qm main
  main=$(gt rev-parse HEAD)
  gt merge -q --no-ff --no-edit side
  merge=$(gt rev-parse HEAD)
  d1=$(git -C "$t/r" diff --no-color --no-ext-diff --binary "$main" "$merge" | shasum -a 256 | cut -d' ' -f1)
  gt switch -q --orphan root; echo r >"$t/r/r.txt"; gt add -A; gt commit -qm root
  root=$(gt rev-parse HEAD)
  gt switch -q main
  gt switch -q -c nl "$main"; printf 'a\nb\nc' >"$t/r/n.txt"; gt add -A; gt commit -qm nl
  nl=$(gt rev-parse HEAD)
  gt switch -q main
  fails=0
  row() { # $1 label, $2 want rc, then the script's args
    local label=$1 want=$2; shift 2
    "$self" -C "$t/r" "$@" >"$t/out" 2>&1; local got=$?
    if [ "$got" = "$want" ]; then echo "ok   $label"; else echo "FAIL $label: want rc $want, got $got"; sed 's/^/     | /' "$t/out"; fails=1; fi
  }
  row "single parent, --parent right"            0 "$main" --parent "$base"
  row "single parent, --only right"              0 "$main" --only m.txt
  row "merge, --parents in order"                0 "$merge" --parents "$main" "$side"
  row "merge, --parents reversed"                1 "$merge" --parents "$side" "$main"
  row "merge, --parents on a one-parent commit"  1 "$main" --parents "$base" "$side"
  row "merge, --parent refused, names --parents" 1 "$merge" --parent "$main"
  row "merge, --only against parent 1"           0 "$merge" --only s.txt
  row "merge, --only against parent 2"           0 "$merge" --against 2 --only m.txt
  row "merge, --only wrong side's names"         1 "$merge" --only m.txt
  row "merge, --only against a rev"              0 "$merge" --against "$base" --only m.txt --only s.txt
  row "merge, --diff-sha256 against parent 1"    0 "$merge" --diff-sha256 "$d1"
  row "merge, --diff-sha256 wrong"               1 "$merge" --diff-sha256 0000
  row "an --against with no parent N"            1 "$main" --against 2 --only m.txt
  row "no checks requested"                      2 "$merge"
  row "root commit, --parent: a FAIL line"       1 "$root" --parent "$base"
  row "root commit, --parents: a FAIL line"      1 "$root" --parents "$base" "$side"
  row "--lines: a last line with no newline"      0 "$nl" --lines n.txt 3
  row "--lines: a wrong count"                    1 "$nl" --lines n.txt 2
  if grep -q "^FAIL  parent: want $base, got ''" <("$self" -C "$t/r" "$root" --parent "$base" 2>&1); then echo "ok   a root commit's --parent failure names no parent"; else echo "FAIL a root commit's --parent failure names no parent"; fails=1; fi
  if grep -q 'use --parents' <("$self" -C "$t/r" "$merge" --parent "$main" 2>&1); then echo "ok   the --parent refusal names --parents"; else echo "FAIL the --parent refusal names --parents"; fails=1; fi
  [ $fails -eq 0 ] && echo "self-test: OK" || echo "self-test: FAILED"
  exit $fails
fi

fail=0
pass_line() { printf 'PASS  %s\n' "$1"; }
fail_line() { printf 'FAIL  %s\n' "$1"; fail=1; }

[ "${1:-}" = "-C" ] || { echo "usage: $0 -C <repo> <commit> [checks...] | --self-test" >&2; exit 2; }
repo=$2; shift 2
[ $# -ge 1 ] || { echo "missing <commit>" >&2; exit 2; }
want=$1; shift

g() { git -C "$repo" "$@"; }
self_sha=$(shasum -a 256 "$0" | cut -d' ' -f1)
printf 'INFO  script %s sha256 %s\n' "$(basename "$0")" "$self_sha"
[ $# -ge 1 ] || { echo "no checks requested: a run that selects nothing proves nothing" >&2; echo "RESULT ERROR"; exit 2; }
full=$(g rev-parse --verify --quiet "$want^{commit}") || { fail_line "commit $want resolves"; echo "RESULT FAIL"; exit 1; }
pass_line "commit resolves: $full"
read -r -a parents <<<"$(g log -1 --format=%P "$full")"

# The side --only and --diff-sha256 compare to: the commit's Nth parent, or a rev.
against=1
side_of() {
  case $against in
    ''|*[!0-9]*) g rev-parse --verify --quiet "$against^{commit}" ;;
    *) [ "$against" -ge 1 ] && [ "$against" -le "${#parents[@]}" ] && echo "${parents[$((against - 1))]}" ;;
  esac
}
only_check() { # the paths collected since the last --only check, against the current side
  [ ${#only[@]} -gt 0 ] || return 0
  local side; side=$(side_of) || side=""
  if [ -z "$side" ]; then fail_line "--only: no side '$against' for $full"; only=(); return; fi
  local got exp
  got=$(g -c core.quotePath=false diff --no-renames --name-only "$side" "$full" | sort)
  exp=$(printf '%s\n' "${only[@]}" | sort)
  if [ "$got" = "$exp" ]; then pass_line "changes exactly, against $side: $(echo $exp)"; else fail_line "changed paths against $side: want [$(echo $exp)], got [$(echo $got)]"; fi
  only=()
}

only=()
msgfile=""
while [ $# -gt 0 ]; do
  case $1 in
    --parent)
      exp=$(g rev-parse --verify --quiet "$2^{commit}") || exp="unresolved:$2"
      if [ ${#parents[@]} -gt 1 ]; then fail_line "parent: $full is a merge commit (${#parents[@]} parents): use --parents"
      elif [ "${parents[*]-}" = "$exp" ]; then pass_line "parent = $exp"; else fail_line "parent: want $exp, got '${parents[*]-}'"; fi
      shift 2 ;;
    --parents)
      e1=$(g rev-parse --verify --quiet "$2^{commit}") || e1="unresolved:$2"
      e2=$(g rev-parse --verify --quiet "$3^{commit}") || e2="unresolved:$3"
      if [ "${parents[*]-}" = "$e1 $e2" ]; then pass_line "parents = $e1 $e2 (in order)"; else fail_line "parents: want '$e1 $e2', got '${parents[*]-}'"; fi
      shift 3 ;;
    --against)
      only_check
      against=$2
      shift 2 ;;
    --msg)
      msgfile=$2
      if [ ! -f "$msgfile" ]; then fail_line "message file $msgfile exists"; else
        a=$(g log -1 --format=%B "$full"); b=$(cat "$msgfile")
        if [ "$a" = "$b" ]; then pass_line "message equals $msgfile"
        else fail_line "message differs from $msgfile:"; diff <(printf '%s\n' "$b") <(printf '%s\n' "$a") | sed 's/^/      /'; fi
      fi
      shift 2 ;;
    --msg-sha256)
      if [ -z "$msgfile" ]; then fail_line "--msg-sha256 needs --msg first"; else
        h=$(shasum -a 256 "$msgfile" | cut -d' ' -f1)
        if [ "$h" = "$2" ]; then pass_line "message file sha256 = $2"; else fail_line "message file sha256: want $2, got $h"; fi
      fi
      shift 2 ;;
    --signed)
      st=$(g log -1 --format='%G?' "$full")
      if [ "$st" = "G" ]; then pass_line "signature good (G, $(g log -1 --format=%GK "$full"))"; else fail_line "signature status '$st' (want G)"; fi
      shift ;;
    --only) only+=("$2"); shift 2 ;;
    --diff-sha256)
      side=$(side_of) || side=""
      if [ -z "$side" ]; then fail_line "--diff-sha256: no side '$against' for $full"; else
        h=$(g diff --no-color --no-ext-diff --binary "$side" "$full" | shasum -a 256 | cut -d' ' -f1)
        if [ "$h" = "$2" ]; then pass_line "diff against $side sha256 = $2"; else fail_line "diff against $side sha256: want $2, got $h"; fi
      fi
      shift 2 ;;
    --file)
      h=$(g show "$full:$2" 2>/dev/null | shasum -a 256 | cut -d' ' -f1)
      if g cat-file -e "$full:$2" 2>/dev/null && [ "$h" = "$3" ]; then pass_line "$2 sha256 = $3"; else fail_line "$2 sha256: want $3, got $h"; fi
      shift 3 ;;
    --lines)
      # awk counts a last line with no newline; wc -l counts newline bytes and would miss it
      n=$(g show "$full:$2" 2>/dev/null | awk 'END { print NR }')
      if [ "$n" = "$3" ]; then pass_line "$2 lines = $3"; else fail_line "$2 lines: want $3, got $n"; fi
      shift 3 ;;
    --branch)
      r=$(g rev-parse --verify --quiet "refs/heads/$2") || r="unresolved"
      if [ "$r" = "$full" ]; then pass_line "branch $2 at commit"; else fail_line "branch $2 at $r, not $full"; fi
      shift 2 ;;
    --remote)
      r=$(g rev-parse --verify --quiet "refs/remotes/$2") || r="unresolved"
      if [ "$r" = "$full" ]; then pass_line "remote ref $2 at commit (local view, no fetch)"; else fail_line "remote ref $2 at $r, not $full (local view, no fetch)"; fi
      shift 2 ;;
    --no-amend-of)
      if g merge-base --is-ancestor "$2" "$full" 2>/dev/null; then pass_line "$2 is an ancestor (new commit, not an amend)"; else fail_line "$2 is NOT an ancestor of $full"; fi
      shift 2 ;;
    *) echo "unknown check: $1" >&2; echo "RESULT ERROR"; exit 2 ;;
  esac
done
only_check

if [ $fail -eq 0 ]; then echo "RESULT PASS"; exit 0; else echo "RESULT FAIL"; exit 1; fi
