#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for package-proxd-bundle.sh's helper refusal (gortyn/7
# secreview S23, F4max-4): a Linux bundle without proxenos-factor (P7-15) and
# a macOS bundle without proxenos-approval (P6-6) are refused BY NAME, before
# anything is read or written. Every CI producer passes its helper, so only
# this table sees the refusal fire. So is a bundle that does not name every guest
# image its proxd embeds, or that names another one (owed release-readiness
# t13/72). The stage rows run tools/licences/stage-guest-licences.sh on made-up
# records, and the last row packages a made-up file for its .sha256 file.
#
# Each call names a --from that does not exist: without the refusal the
# script dies there instead, with another message, and each row's control
# (the same call with the helper) proves the call reaches that point. Nothing is
# built.
# PACKAGE_UNDER_TEST overrides the script (a splice).
# Run by ci.yml's agent-hooks job; registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
PACKAGE="${PACKAGE_UNDER_TEST:-$here/package-proxd-bundle.sh}"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/package-helpers-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
fails=0
unset PROXENOS_ALLOW_NO_LICENCES PROXENOS_REQUIRE_LICENCES PROXENOS_REQUIRE_SPDX_SBOM
# The .sha256 row commits in a scratch repository, never in the caller's.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR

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
linux_guests=(--guest g/proxenos-firecracker-guest.tar.zst)
row linux-with-factor-reaches-from '--from is not a directory' \
  --os linux --arch x86_64 --binary proxd --binary proxenos-factor "${linux_guests[@]}"
row macos-without-approval 'a macos bundle must carry --binary proxenos-approval' \
  --os macos --arch aarch64 --binary proxd
row macos-with-approval-reaches-from '--from is not a directory' \
  --os macos --arch aarch64 --binary proxd --binary proxenos-approval \
  --guest g/proxenos-macos-guest.tar.zst

row linux-without-firecracker-guest 'licence texts of proxenos-firecracker-guest' \
  --os linux --arch x86_64 --binary proxd --binary proxenos-factor
# proxd holds no container image since ADR 0039.
row linux-with-the-former-container-image 'does not carry proxenos-base-image' \
  --os linux --arch x86_64 --binary proxd --binary proxenos-factor "${linux_guests[@]}" \
  --guest g/proxenos-base-image.tar.zst
row macos-with-another-guest 'licence texts of proxenos-macos-guest' \
  --os macos --arch aarch64 --binary proxd --binary proxenos-approval "${linux_guests[@]}"
row linux-with-a-guest-it-does-not-carry 'does not carry proxenos-macos-guest' \
  --os linux --arch x86_64 --binary proxd --binary proxenos-factor "${linux_guests[@]}" \
  --guest g/proxenos-macos-guest.tar.zst
row windows-without-guest 'licence texts of proxenos-windows-guest' \
  --os windows --arch x86_64 --binary proxd.exe
PROXENOS_ALLOW_NO_LICENCES=1 row windows-opted-out-reaches-from '--from is not a directory' \
  --os windows --arch x86_64 --binary proxd.exe
PROXENOS_ALLOW_NO_LICENCES=1 PROXENOS_REQUIRE_LICENCES=1 row windows-opt-out-overridden \
  'licence texts of proxenos-windows-guest' --os windows --arch x86_64 --binary proxd.exe

# stage <name> <want exit> <want text in the output or stderr> <archive...>
STAGE_SCRIPT="${STAGE_UNDER_TEST:-$here/../tools/licences/stage-guest-licences.sh}"
stage() {
  local name="$1" want_rc="$2" want="$3" rc=0
  shift 3
  "$BASH" "$STAGE_SCRIPT" "$tmp/staged-$name" "$@" 2>"$tmp/err" || rc=$?
  if [ "$rc" -eq "$want_rc" ] \
    && grep -Fqs -- "$want" "$tmp/err" "$tmp/staged-$name/GUEST-LICENSES.txt"; then
    printf 'PASS  %s\n' "$name"
  else
    printf 'FAIL  %s (exit %s, wanted %s and: %s)\n' "$name" "$rc" "$want_rc" "$want"; fails=$((fails + 1))
    while IFS= read -r l; do printf '    | %s\n' "$l"; done <"$tmp/err"
  fi
}
for g in one two three; do
  for f in ".tar.zst" "-LICENSES.txt" "-packages.jsonl"; do echo "$g$f" >"$tmp/$g$f"; done
done
stage stage-both 0 'two-LICENSES.txt' "$tmp/one.tar.zst" "$tmp/two.tar.zst"
for f in GUEST-LICENSES.txt guest-packages/one-packages.jsonl guest-packages/two-packages.jsonl; do
  [ -s "$tmp/staged-stage-both/$f" ] || { echo "FAIL  stage-both left no $f"; fails=$((fails + 1)); }
done
: >"$tmp/three-LICENSES.txt"
stage stage-empty-texts 1 'three-LICENSES.txt: missing or empty' "$tmp/one.tar.zst" "$tmp/three.tar.zst"
rm "$tmp/two-packages.jsonl"
stage stage-no-package-list 1 'two-packages.jsonl: missing or empty' "$tmp/two.tar.zst"
stage stage-nothing-named 1 'no guest archive named'

# The .sha256 beside a bundle is its hash alone, also when the bundle's path holds
# a backslash, as on a Windows runner (owed release-readiness t13/182). The one
# row that packages: a made-up proxd.exe, from a scratch repository, since the
# script packages a clean commit only.
sha256_file_row() {
  local name=sha256-file-is-the-bare-hash repo="$tmp/repo" out="$tmp/a\\b" bundle got want probe
  mkdir -p "$repo/scripts" "$repo/tools/selfhost" "$tmp/bin" "$tmp/release" "$out"
  cp "$PACKAGE" "$repo/scripts/package-proxd-bundle.sh"
  printf '[workspace.package]\nversion = "0.0.0"\n' >"$repo/Cargo.toml"
  touch "$repo/Cargo.lock" "$repo/NOTICE" "$repo/tools/selfhost/selfhost"
  echo made-up >"$tmp/release/proxd.exe"
  if ! { git init -q "$repo" && git -C "$repo" add -A \
    && git -C "$repo" -c user.name=t -c user.email=t@t -c commit.gpgsign=false \
      -c core.hooksPath=/dev/null commit -qm base; }; then
    echo "FAIL  $name (no scratch repository)"; fails=$((fails + 1)); return
  fi
  # The fault is GNU sha256sum's, and perl's shasum has it too; macOS's own
  # sha256sum does not, so there shasum stands in for it.
  echo probe >"$out/probe"
  probe="$(sha256sum "$out/probe" 2>/dev/null)"
  if [ "${probe:0:1}" != "\\" ]; then
    printf '#!/bin/sh\nexec shasum -a 256 "$@"\n' >"$tmp/bin/sha256sum"
    chmod +x "$tmp/bin/sha256sum"
    probe="$(PATH="$tmp/bin:$PATH" sha256sum "$out/probe")"
  fi
  [ "${probe:0:1}" = "\\" ] \
    || { echo "FAIL  $name (no sha256sum here shows the fault)"; fails=$((fails + 1)); return; }
  rm "$out/probe"
  if ! PATH="$tmp/bin:$PATH" CARGO_ABOUT="$tmp/absent" PROXENOS_ALLOW_NO_LICENCES=1 \
    "$BASH" "$repo/scripts/package-proxd-bundle.sh" --os windows --arch x86_64 \
    --binary proxd.exe --from "$tmp/release" --out "$out" >"$tmp/out.log" 2>"$tmp/err"; then
    echo "FAIL  $name (not packaged)"; fails=$((fails + 1))
    while IFS= read -r l; do printf '    | %s\n' "$l"; done <"$tmp/err"
    return
  fi
  for bundle in "$out"/*.tar.zst; do :; done
  got="$(cat "$bundle.sha256")"
  want="$(shasum -a 256 <"$bundle")"
  if [ "$got" = "${want%% *}" ] && [ "${#got}" -eq 64 ]; then
    printf 'PASS  %s\n' "$name"
  else
    printf 'FAIL  %s (the file holds: %s)\n' "$name" "$got"; fails=$((fails + 1))
  fi
}
sha256_file_row

if [ -e "$tmp/out" ]; then echo "FAIL  nothing-written ($tmp/out exists)"; fails=$((fails + 1)); fi
if [ "$fails" -ne 0 ]; then echo "test-package-bundle-helpers: $fails row(s) FAILED"; exit 1; fi
echo 'test-package-bundle-helpers: every row PASSED'
