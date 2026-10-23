#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The mutation twin of macos/tools/assert-signing-files.sh (gortyn/phase-7,
# P7-15): the ONE part of the Mac signing-files pin the PR lane runs (ruled
# 2026-10-13). An enforcer that wrongly passes is silent until the change it
# should have named has merged, so this proves it fires.
#
# It never touches the checkout. It copies the pinned paths' tracked files
# and the enforcer (the working tree's bytes) into a scratch git repository,
# commits them and tags the commit `base`, and asserts, each from a clean tree:
#
#   - the clean tree PASSES;
#   - a one-byte edit (a fresh mtime) to a file under EACH pinned path FAILS,
#     naming that file — uncommitted, and once committed;
#   - a new untracked file inside a pinned directory FAILS, naming it;
#   - a deleted pinned file FAILS, and so does a pinned path in neither the
#     base nor HEAD (the presence check, which no diff can stand in for);
#   - a one-byte edit OUTSIDE the pins (main.swift) PASSES;
#   - no base ref is a usage error (exit 2), and an unknown one FAILS.
#
# The pinned list is held here too (EXPECTED), so dropping a path from the
# enforcer fails this twin until the twin is edited as well.
#
# Usage: macos/tools/test-assert-signing-files.sh

set -euo pipefail

EXPECTED=(
  "crates/proxenos-piv-attestation/"
  "crates/proxenos-piv-card/"
  "macos/proxenos-factor-ffi/"
  "scripts/build-approval-helper-macos.sh"
  "macos/proxenos-approval/FactorFFI.swift"
)
ENFORCER="macos/tools/assert-signing-files.sh"
OUTSIDE="macos/proxenos-approval/main.swift"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
REPO="${SCRATCH}/repo"

failures=0
ok()  { printf 'ok    %s\n' "$*"; }
bad() { printf 'FAIL  %s\n' "$*"; failures=$((failures + 1)); }

# A read loop, not mapfile: macOS's bash is 3.2.
PINNED=()
while IFS= read -r path; do PINNED+=("$path"); done < <("${REPO_ROOT}/${ENFORCER}" --paths)
if [ "${PINNED[*]}" = "${EXPECTED[*]}" ]; then
  ok "the enforcer pins the ${#EXPECTED[@]} expected paths"
else
  bad "the enforcer pins [${PINNED[*]}], expected [${EXPECTED[*]}]"
fi

# The scratch repository: the pinned paths' tracked files, the enforcer and
# the one unpinned file, copied from the working tree.
mkdir -p "$REPO"
(cd "$REPO_ROOT" && git ls-files -z -- "${PINNED[@]}" "$OUTSIDE" | tar --null -T - -cf -) \
  | tar -xf - -C "$REPO"
mkdir -p "${REPO}/$(dirname "$ENFORCER")"
cp "${REPO_ROOT}/${ENFORCER}" "${REPO}/${ENFORCER}"
# The scratch repo and the enforcer run in it see no global or system git
# config (a signing default, a hooks path), only these names.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
git_() { git -C "$REPO" -c user.name=twin -c user.email=twin@invalid "$@"; }
# `base` is a TAG on the first commit, so a mutation committed on `work`
# moves HEAD and never the base.
git_ init -q -b work
git_ add -A
git_ commit -qm base
git_ tag base
BASE_SHA="$(git_ rev-parse HEAD)"

# Run the enforcer in the scratch repo: its exit code, its output in $OUT.
OUT=""
run() {
  local rc=0
  OUT="$(cd "$REPO" && "./${ENFORCER}" "$@" 2>&1)" || rc=$?
  return "$rc"
}
expect_pass() {
  if run base; then ok "$1"; else bad "$1: expected PASS"; printf '%s\n' "$OUT"; fi
}
expect_fail_naming() {
  local name="$1" file="$2" rc=0
  run base || rc=$?
  if [ "$rc" -eq 1 ] && grep -qF -- "$file" <<<"$OUT"; then
    ok "$name"
  else
    bad "$name: expected FAIL naming $file (exit $rc)"
    printf '%s\n' "$OUT"
  fi
}
# Back to `base`, the working tree clean.
reset() {
  git_ reset -q --hard base
  git_ clean -qfd
}

expect_pass "the clean tree passes"

for path in "${PINNED[@]}"; do
  # sed, not head: it reads the whole listing, so a long one never SIGPIPEs
  # git under pipefail.
  file="$(git_ ls-files -- "$path" | sed -n 1p)"
  if [ -z "$file" ]; then
    bad "the pinned path ${path} lists no tracked file (renamed? the pin list must follow)"
    continue
  fi
  printf 'x' >>"${REPO}/${file}"
  expect_fail_naming "a one-byte edit under ${path} fails (uncommitted)" "$file"
  git_ commit -qam "edit ${file}"
  expect_fail_naming "a one-byte edit under ${path} fails (committed)" "$file"
  reset
done

for path in "${PINNED[@]}"; do
  case "$path" in
    */)
      [ -d "${REPO}/${path}" ] || continue # already named above
      new="${path}twin-untracked.rs"
      printf 'x' >"${REPO}/${new}"
      expect_fail_naming "a new untracked file in ${path} fails" "$new"
      reset
      ;;
  esac
done

# A fixed pinned FILE, so a stale entry in the list can never be the victim.
victim="macos/proxenos-approval/FactorFFI.swift"
git_ rm -q -- "$victim"
git_ commit -qm "delete ${victim}"
expect_fail_naming "a deleted pinned file fails" "$victim"
reset

# A pinned path absent at the base AND at HEAD (a typo, a rename the list
# missed): no diff to see, so only the presence check names it.
git_ rm -q -- "$victim"
git_ commit -qm "no ${victim} anywhere"
git_ tag -f base >/dev/null
expect_fail_naming "a pinned path in neither tree fails" "$victim"
git_ tag -f base "$BASE_SHA" >/dev/null
reset

printf 'x' >>"${REPO}/${OUTSIDE}"
expect_pass "a one-byte edit outside the pins (${OUTSIDE}) passes"
reset

rc=0
(cd "$REPO" && "./${ENFORCER}" >/dev/null 2>&1) || rc=$?
if [ "$rc" -eq 2 ]; then ok "no base ref is a usage error"; else bad "no base ref: exit $rc, expected 2"; fi
rc=0
run no-such-ref || rc=$?
if [ "$rc" -eq 1 ] && grep -q "base ref 'no-such-ref' not found" <<<"$OUT"; then
  ok "an unknown base ref fails"
else
  bad "an unknown base ref: exit $rc"
  printf '%s\n' "$OUT"
fi

if [ "$failures" -eq 0 ]; then
  echo "test-assert-signing-files.sh: every expectation held"
else
  echo "test-assert-signing-files.sh: ${failures} expectation(s) failed"
  exit 1
fi
