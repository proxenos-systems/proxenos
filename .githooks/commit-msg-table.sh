#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The commit-msg hook's rule 7 (scripts/checks.sh staged), as a hermetic table:
# the hook is copied into a throwaway tree beside a fake scripts/checks.sh that
# exits as each case asks and writes a report like the real one, so every
# outcome is judged without a repository, a network or the real command.
#   .githooks/commit-msg-table.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/commit-msg-table.XXXXXX") || exit 2
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/t/.githooks" "$tmp/t/scripts"
cp "$here/commit-msg" "$tmp/t/.githooks/commit-msg"
# a stand-in for rule 5's address check, which passes every message: so rule 5 runs, or is skipped, as python3 allows
printf 'import sys\nsys.exit(0)\n' >"$tmp/t/scripts/check-private-addresses.py"
cat >"$tmp/t/scripts/checks.sh" <<'EOF'
#!/usr/bin/env bash
# fake checks.sh: FAKE_RC is its exit; a report with one real-hit line and one advisory line
d=$(dirname "$0")
echo called >>"$d/../calls"
r="$d/../report.txt"
printf '%s\n' "r4   FAIL     disclosure scan" \
  "       real hit: fix before committing: P4-path docs/note.md:3 sha256 0123456789ab | a home or scratch path | the line" \
  "       advisory: P2-uuid docs/x.md:1 sha256 0123456789ab | a uuid outside the ruled nextest line | the line" >"$r"
echo "checks staged: report $r"
[ -n "${FAKE_CRASH:-}" ] || echo "VERDICT: FAIL"
[ -n "${FAKE_CRASH:-}" ] && echo "Traceback (most recent call last): planted" >&2
[ "${FAKE_RC:-0}" = 2 ] && [ -z "${FAKE_SCAN_CRASH:-}" ] && echo "check-disclosure: ERROR: the private list is required on this clone" >&2
[ -n "${FAKE_SCAN_CRASH:-}" ] && echo "       the scanner crashed (exit 1, no report):" >>"$r"
exit "${FAKE_RC:-0}"
EOF
printf 'fix: y\n\nBody.\n\nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>\n' >"$tmp/msg"
fails=0
n=0
case_() { # name | expect rc | env assignments... ; then checks on the output
  local name=$1 want=$2; shift 2
  n=$((n+1))
  rm -f "$tmp/t/calls"
  out=$(env "$@" PROXENOS_ADDRESS_DENYLIST="$tmp/none" bash "$tmp/t/.githooks/commit-msg" "$tmp/msg" 2>&1); rc=$?
  if [ "$rc" = "$want" ]; then ok=1; else ok=0; fi
  last_out=$out
  if [ $ok = 1 ]; then echo "PASS $name"; else echo "FAIL $name (rc $rc, want $want)"; echo "$out" | sed 's/^/     | /'; fails=$((fails+1)); fi
}
expect_out() { # name | grep pattern | 1 present / 0 absent
  n=$((n+1))
  if printf '%s\n' "$last_out" | grep -q -- "$2"; then got=1; else got=0; fi
  if [ "$got" = "$3" ]; then echo "PASS $1"; else echo "FAIL $1"; printf '%s\n' "$last_out" | sed 's/^/     | /'; fails=$((fails+1)); fi
}
case_ "a PASS or JUDGE run passes the commit" 0 FAKE_RC=0
expect_out "  and says nothing refuses it" "advisory: nothing here refuses the commit" 1
case_ "a FAIL or INCOMPLETE run with no real hit passes (advisory)" 0 FAKE_RC=1
expect_out "  and keeps the advisory line, with its verdict" "checks staged: FAIL (advisory: nothing here refuses" 1
case_ "a run that crashed (no VERDICT line) refuses the commit" 1 FAKE_RC=1 FAKE_CRASH=1
expect_out "  and says the command crashed and nothing was scanned" \
  "refused: scripts/checks.sh staged crashed (exit 1, no verdict): nothing was scanned." 1
expect_out "  and is not read as an advisory pass" "advisory: nothing here refuses" 0
case_ "a real hit (exit 3) refuses the commit" 1 FAKE_RC=3
expect_out "  the refusal names the class and the place" "P4-path docs/note.md:3 (a home or scratch path)" 1
expect_out "  the refusal names the answered-stop way out" "docs/decisions/answered/README.md" 1
expect_out "  the refusal never suggests --no-verify" "no-verify" 0
expect_out "  the refusal lists no advisory line" "P2-uuid" 0
expect_out "  the refusal prints no matched text" "the line" 0
case_ "an input it cannot read (exit 2) refuses the commit" 1 FAKE_RC=2
expect_out "  and shows why" "private list is required" 1
expect_out "  and says it could not read its input" "could not read its input" 1
case_ "a scanner crash (exit 2, the report says so) refuses the commit, as before" 1 FAKE_RC=2 FAKE_SCAN_CRASH=1
expect_out "  and says the scanner crashed and nothing was scanned" \
  "the disclosure scanner crashed (scripts/checks.sh staged): nothing was scanned." 1
expect_out "  and never says it could not read its input" "could not read its input" 0
case_ "under PROXENOS_CHECKS_INNER the step does not run" 0 FAKE_RC=3 PROXENOS_CHECKS_INNER=1
n=$((n+1)); if [ -f "$tmp/t/calls" ]; then echo "FAIL   and checks.sh was not called"; fails=$((fails+1)); else echo "PASS   and checks.sh was not called"; fi
mkdir -p "$tmp/nopy"
for c in bash dirname sed head tail grep printf env rm cat; do p=$(command -v "$c") && ln -sf "$p" "$tmp/nopy/$c"; done
case_ "no python3: skipped with a line, the commit passes" 0 FAKE_RC=3 PATH="$tmp/nopy"
expect_out "  the skip says so" "SKIPPED rule 7" 1
mkdir -p "$tmp/stubpy"
printf '#!/bin/sh\necho "Python was not found" >&2\nexit 49\n' >"$tmp/stubpy/python3"; chmod +x "$tmp/stubpy/python3"
case_ "a python3 on PATH that cannot run (a stub that exits nonzero): skipped as no python3, the commit passes" 0 \
  FAKE_RC=3 PATH="$tmp/stubpy:$PATH"
expect_out "  rule 5's skip says so" "SKIPPED rule 5" 1
expect_out "  rule 7's skip says so" "SKIPPED rule 7" 1
case_ "a python3 that runs: rule 5 runs, with no skip line" 0 FAKE_RC=0
expect_out "  and prints no SKIPPED rule 5 line" "SKIPPED rule 5" 0
case_ "a PYTHONHOME that breaks only a plain python3 (the checks run -I): a real hit still refuses" 1 \
  FAKE_RC=3 PYTHONHOME=/nonexistent
expect_out "  and nothing is skipped" "SKIPPED" 0
echo "$((n-fails))/$n cases pass"
[ "$fails" -eq 0 ]
