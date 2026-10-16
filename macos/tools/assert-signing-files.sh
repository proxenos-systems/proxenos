#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Assert the Mac approval helper's YubiKey path is byte-unchanged (gortyn/
# phase-7, decision 18 and P7-15; ruled 2026-10-13, the fifth path ruled
# 2026-10-14: "pin the fifth path").
#
# `proxenos-approval` links Rust into its one Mach-O: the attestation decode,
# the shim's marshaling, and the token's raw reads. A quiet edit to any of
# them changes what the YubiKey mode accepts at enroll or reads at an ask,
# with nothing in the Swift a reviewer reads. SIGNING_FILES are those bytes,
# plus the build script's link line (what is linked) and the ONE Swift file
# that calls the shim. Three checks:
#
#   1. every pinned path exists in the tree, so a renamed path never pins
#      nothing;
#   2. the pinned paths are BYTE-UNCHANGED against the merge base with the
#      base ref, the working tree included;
#   3. no untracked file sits inside a pinned path (check 2 cannot see one).
#
# HAND-RUN, like ios/tools/assert-bounded-egress.sh: in the pre-push review
# round and in the security review, with the base ref as arg 1 — the
# integration branch during the phase (gortyn/phase-7), `main` after its
# close. An intended change lands with this script's FAIL line in its commit
# body. No workflow runs it: a PR-lane pin would go red on the phase-close PR,
# which changes every pinned file by design, and the merge queue carries no
# label escape (ruled 2026-10-13: "may get added to CI later but not yet").
# Its mutation twin, macos/tools/test-assert-signing-files.sh, runs on the PR
# lane and proves it fires.
#
# NOT pinned: every other Swift file (main.swift, Kind.swift, ClassifyToken.swift
# and the other pure files beside them), so a Touch ID or banner edit never
# fires it. The pin holds ONE way: a FAIL means a pinned file
# changed, but an unpinned Swift file could call the shim itself, so the
# review round also checks that FactorFFI.swift is the only Swift file that
# names it.
#
# Usage: macos/tools/assert-signing-files.sh <base-ref>
#        macos/tools/assert-signing-files.sh --paths     (the pinned paths)

set -euo pipefail

SIGNING_FILES=(
  # Decision 18's ONE attestation decode and its refusal predicate.
  "crates/proxenos-piv-attestation/"
  # The token's raw reads and their verdicts (7.2b): the APDUs, serial
  # pinning, readiness and enroll's cross-check.
  "crates/proxenos-piv-card/"
  # The shim: its marshaling, its hand-authored header, its own lock.
  "macos/proxenos-factor-ffi/"
  # The link line: what goes into the helper.
  "scripts/build-approval-helper-macos.sh"
  # The ONE Swift file of shim calls.
  "macos/proxenos-approval/FactorFFI.swift"
)

if [ "${1:-}" = --paths ]; then
  printf '%s\n' "${SIGNING_FILES[@]}"
  exit 0
fi
[ $# -eq 1 ] || { echo "usage: macos/tools/assert-signing-files.sh <base-ref>" >&2; exit 2; }
BASE_REF="$1"
REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

fail=0
note() { printf '  %s\n' "$*"; }
pass() { printf 'PASS  %s\n' "$*"; }
bad()  { printf 'FAIL  %s\n' "$*"; fail=1; }

# --- 1. every pinned path is in the tree --------------------------------------
missing=()
for path in "${SIGNING_FILES[@]}"; do
  [ -n "$(git ls-files -- "$path")" ] || missing+=("$path")
done
if [ ${#missing[@]} -eq 0 ]; then
  pass "the ${#SIGNING_FILES[@]} pinned paths are all in the tree"
else
  bad "pinned paths missing from the tree (renamed? the list must follow)"
  for path in "${missing[@]}"; do note "$path"; done
fi

# --- 2. byte-unchanged vs the base ref's merge base ---------------------------
if ! git rev-parse --verify --quiet "${BASE_REF}^{commit}" >/dev/null; then
  bad "base ref '$BASE_REF' not found — pass one explicitly"
else
  merge_base="$(git merge-base HEAD "$BASE_REF")"
  if git diff --quiet "$merge_base" -- "${SIGNING_FILES[@]}"; then
    pass "the ${#SIGNING_FILES[@]} pinned paths are byte-unchanged vs ${BASE_REF} (${merge_base:0:12})"
  else
    bad "pinned paths changed vs ${BASE_REF} (${merge_base:0:12})"
    git diff --name-status "$merge_base" -- "${SIGNING_FILES[@]}" | while read -r l; do note "$l"; done
  fi
fi

# --- 3. nothing untracked inside a pinned path --------------------------------
untracked="$(git ls-files --others --exclude-standard -- "${SIGNING_FILES[@]}")"
if [ -z "$untracked" ]; then
  pass "no untracked file inside a pinned path"
else
  bad "untracked files inside pinned paths (check 2 cannot see them)"
  printf '%s\n' "$untracked" | while read -r f; do note "$f"; done
fi

exit "$fail"
