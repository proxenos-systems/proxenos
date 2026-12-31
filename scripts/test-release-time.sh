#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Table for the two app build scripts' refusal of a release build without its
# release's date, and their warning in a build by hand (owed release-readiness
# t13/61). release.yml always sets the date, so only this table sees the refusal
# fire. Each row runs the real script up to a
# later refusal, which every control reaches: licence texts without a prebuilt
# frontend. `uname` and `rustc` are stand-ins, so both scripts run on any host.
# Nothing is built or downloaded.
# DMG_UNDER_TEST and APPIMAGE_UNDER_TEST override a script (a splice).
# Run by ci.yml's agent-hooks job. panoptest's release-time-table suite and its
# discriminate-release-time twin read the counts written at the end.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
DMG="${DMG_UNDER_TEST:-$here/build-app-dmg-macos.sh}"
APPIMAGE="${APPIMAGE_UNDER_TEST:-$here/build-app-appimage-linux.sh}"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/release-time-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/Darwin" "$tmp/Linux"
for os in Darwin Linux; do
  printf '#!/bin/sh\necho %s\n' "$os" >"$tmp/$os/uname"
  printf '#!/bin/sh\necho "host: test"\n' >"$tmp/$os/rustc"
  chmod +x "$tmp/$os/uname" "$tmp/$os/rustc"
done
run=0 fails=0
REFUSED='needs PROXENOS_RELEASE_TIME'
PASSED='PROXENOS_THIRD_PARTY_LICENCES is set and PROXENOS_PREBUILT_APP_DIST is not'
WARNED='WARNING: this app gets no release date'

# row <name> <want stderr substring> <hosts whose script warns> <env
# assignments...>: both scripts must fail, saying it and not the other, and only
# those named warn.
row() {
  local name="$1" want="$2" warns="$3" other="$PASSED" os script rc warn warned
  shift 3
  [ "$want" = "$PASSED" ] && other="$REFUSED"
  for os in Darwin Linux; do
    run=$((run + 1))
    script="$DMG"; [ "$os" = Linux ] && script="$APPIMAGE"
    rc=0
    env -i PATH="$tmp/$os:$PATH" HOME="$tmp" APP_ONLY=1 PROXENOS_THIRD_PARTY_LICENCES=x "$@" \
      "$BASH" "$script" >"$tmp/out" 2>"$tmp/err" || rc=$?
    warn=no; case " $warns " in *" $os "*) warn=yes ;; esac
    warned=no; grep -Fq -- "$WARNED" "$tmp/err" && warned=yes
    if [ "$rc" -eq 0 ] || ! grep -Fq -- "$want" "$tmp/err" || grep -Fq -- "$other" "$tmp/err" \
      || [ "$warned" != "$warn" ]; then
      printf 'FAIL  %s, %s (exit %s, want: %s; a warning: %s)\n' "$name" "$os" "$rc" "$want" "$warn"; fails=$((fails + 1))
      while IFS= read -r l; do printf '    | %s\n' "$l"; done <"$tmp/err"
    else
      printf 'PASS  %s, %s\n' "$name" "$os"
    fi
  done
}

need=PROXENOS_REQUIRE_RELEASE_TIME=1
row missing "$REFUSED" "" "$need"
row empty "$REFUSED" "" "$need" PROXENOS_RELEASE_TIME=
row not-digits "$REFUSED" "" "$need" PROXENOS_RELEASE_TIME=2027-03-03
row milliseconds "$REFUSED" "" "$need" PROXENOS_RELEASE_TIME=1804118399000
row good "$PASSED" "" "$need" PROXENOS_RELEASE_TIME=1804118399
row app-only "$PASSED" "Darwin Linux"
# Ad-hoc: scripts/sign-app-dmg-macos.sh can still sign and notarize it later.
row not-a-release "$PASSED" "Darwin Linux" APP_ONLY=0
# A notarized DMG built by hand. The names are stand-ins: nothing is signed here.
hand=(APP_ONLY=0 NOTARIZE=1 SIGN_IDENTITY=x NOTARY_PROFILE=x)
row by-hand "$PASSED" "Darwin Linux" "${hand[@]}"
row by-hand-not-digits "$PASSED" "Darwin Linux" "${hand[@]}" PROXENOS_RELEASE_TIME=soon
row by-hand-good "$PASSED" "" "${hand[@]}" PROXENOS_RELEASE_TIME=1804118399

if [ -n "${PANOPTEST_COUNTS_FILE:-}" ]; then
  printf '{"run": %d, "failed": %d}\n' "$run" "$fails" >"$PANOPTEST_COUNTS_FILE" || exit 3
fi
if [ "$fails" -ne 0 ]; then
  printf '%s row(s) failed\n' "$fails"
  exit 1
fi
echo "all rows passed"
