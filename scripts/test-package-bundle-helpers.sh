#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for package-proxd-bundle.sh's helper refusal (gortyn/7
# secreview S23, F4max-4): a Linux bundle without proxenos-factor (P7-15) and
# a macOS bundle without proxenos-approval (P6-6) are refused BY NAME, before
# anything is read or written. Every CI producer passes its helper, so only
# this table sees the refusal fire.
#
# Each call names a --from that does not exist: without the refusal the
# script dies there instead, with another message, and each row's control
# (the same call with the helper) proves the call reaches that point. Nothing
# is built or packaged. PACKAGE_UNDER_TEST overrides the script (a splice).
# Run by ci.yml's agent-hooks job; registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
PACKAGE="${PACKAGE_UNDER_TEST:-$here/package-proxd-bundle.sh}"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/package-helpers-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
fails=0

# row <name> <want stderr substring> <args...>: the call must fail, saying it.
row() {
  local name="$1" want="$2" rc=0
  shift 2
  "$BASH" "$PACKAGE" "$@" --from "$tmp/absent" --out "$tmp/out" >"$tmp/out.log" 2>"$tmp/err" || rc=$?
  if [ "$rc" -eq 0 ]; then
    printf 'FAIL  %s (exit 0)\n' "$name"; fails=$((fails + 1))
  elif ! grep -Fq -- "$want" "$tmp/err"; then
    printf 'FAIL  %s (exit %s, missing: %s)\n' "$name" "$rc" "$want"; fails=$((fails + 1))
    while IFS= read -r l; do printf '    | %s\n' "$l"; done <"$tmp/err"
  else
    printf 'PASS  %s\n' "$name"
  fi
}

row linux-without-factor 'a linux bundle must carry --binary proxenos-factor' \
  --os linux --arch x86_64 --binary proxd
row linux-with-factor-reaches-from '--from is not a directory' \
  --os linux --arch x86_64 --binary proxd --binary proxenos-factor
row macos-without-approval 'a macos bundle must carry --binary proxenos-approval' \
  --os macos --arch aarch64 --binary proxd
row macos-with-approval-reaches-from '--from is not a directory' \
  --os macos --arch aarch64 --binary proxd --binary proxenos-approval

if [ -e "$tmp/out" ]; then echo "FAIL  nothing-written ($tmp/out exists)"; fails=$((fails + 1)); fi
if [ "$fails" -ne 0 ]; then echo "test-package-bundle-helpers: $fails row(s) FAILED"; exit 1; fi
echo 'test-package-bundle-helpers: every row PASSED'
