#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Assert Proxenos Root's bounded egress (byzantion/10.4).
#
# Root holds the mesh's root of trust in the Secure Enclave. Before this
# milestone it made no network calls at all: ceremony requests arrive as files
# and signed artifacts leave as files, and that isolation is a security property
# rather than an accident. The subscription pane is admitted as a SCOPED
# exception, and this script is what keeps it scoped:
#
#   1. exactly ONE file in the app target may speak the network, and it must be
#      EntitlementClient.swift;
#   2. no App Transport Security exception anywhere — a build that could reach
#      a plaintext or otherwise-weakened origin defeats (1) by widening what
#      that one client may talk to;
#   3. the eight ceremony and signing files are BYTE-UNCHANGED against the
#      merge base — the claim "the signing paths were not touched" proven by
#      diff rather than asserted in a commit message.
#
# HONEST LIMIT: there is no iOS CI lane. This is runbook-invoked, and its output
# belongs in the commit body of any change to ios/. It is a tripwire for
# accidental widening, not a sandbox.
#
# Usage: ios/tools/assert-bounded-egress.sh [base-ref]     (default: main)

set -euo pipefail

BASE_REF="${1:-main}"
REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

APP_DIR="ios/ProxenosRoot/ProxenosRoot"
PBXPROJ="ios/ProxenosRoot/ProxenosRoot.xcodeproj/project.pbxproj"
EXPECTED_CLIENT="EntitlementClient.swift"

# The files whose bytes are the milestone's claim. Ceremony composition,
# signing, custody, and the artifacts they produce.
SIGNING_FILES=(
  "$APP_DIR/CeremonyEngine.swift"
  "$APP_DIR/CeremonyRequest.swift"
  "$APP_DIR/RootSigner.swift"
  "$APP_DIR/SecureEnclaveSigner.swift"
  "$APP_DIR/MeshCertFFI.swift"
  "$APP_DIR/RootQR.swift"
  "$APP_DIR/Baseline.swift"
  "$APP_DIR/MembershipDiff.swift"
  # gortyn/1.1 Chunk E (the M7 SIGNING_FILES review): the grant plane's
  # MembershipDiff twin — it computes the diff sections AND the canonical
  # row strings the approver reads, so a quiet edit here changes what a
  # human believes they are signing.
  "$APP_DIR/GrantDiff.swift"
)

# Every app-level way to open a socket. NSURLConnection and CFStream are long
# deprecated and would never be reached for by new code, which is exactly why
# they belong here.
NETWORK_SYMBOLS='URLSession|URLRequest|NWConnection|NWBrowser|NWListener|CFStream|NSURLConnection|Network\.framework|socket\('

# The ATS vehicle and the leaf keys it can carry. `NSAppTransportSecurity` is
# the parent `invariants.md` names, and it is load-bearing on its own: the
# dictionary under it can weaken the posture through a key none of the three
# below mention (`NSAllowsArbitraryLoadsInWebContent`, a future addition),
# so matching only the leaves would let the widening arrive unnamed. In this
# app the token would show up as an `INFOPLIST_KEY_NSAppTransportSecurity…`
# build setting, which this pattern matches by substring.
ATS_SYMBOLS='NSAppTransportSecurity|NSAllowsArbitraryLoads|NSExceptionDomains|NSExceptionAllowsInsecureHTTPLoads'

fail=0
note() { printf '  %s\n' "$*"; }
pass() { printf 'PASS  %s\n' "$*"; }
bad()  { printf 'FAIL  %s\n' "$*"; fail=1; }

# --- 1. exactly one network-bearing file ------------------------------------
matches="$(grep -lE "$NETWORK_SYMBOLS" "$APP_DIR"/*.swift 2>/dev/null || true)"
count="$(printf '%s' "$matches" | grep -c . || true)"

if [ "$count" -eq 1 ] && [ "$(basename "$matches")" = "$EXPECTED_CLIENT" ]; then
  pass "exactly one network-bearing file: $EXPECTED_CLIENT"
else
  bad "expected exactly one network-bearing file ($EXPECTED_CLIENT); found $count"
  printf '%s\n' "$matches" | while read -r m; do [ -n "$m" ] && note "$m"; done
fi

# --- 2. no ATS exception ----------------------------------------------------
# The app generates its Info.plist from build settings
# (GENERATE_INFOPLIST_FILE = YES), so the pbxproj is where an exception would
# actually live; any committed plist is checked too, for the day that changes.
#
# The premise first. A check that scans the wrong bytes prints the same PASS as
# one that scans the right ones, and that PASS is quoted in commit bodies as
# evidence — which is exactly how the single-grep form survived (it passed
# `--include='*.plist'` alongside an explicitly-named pbxproj, and grep applies
# the glob to every path it is handed, not just the ones it walks). So assert a
# token that MUST be in the pbxproj before believing anything about the tokens
# that must not be.
if grep -qE 'GENERATE_INFOPLIST_FILE' "$PBXPROJ" 2>/dev/null; then
  note "self-test: GENERATE_INFOPLIST_FILE is visible in the pbxproj"
else
  bad "self-test: GENERATE_INFOPLIST_FILE not found in $PBXPROJ — either the file moved or this grep cannot read it; the ATS result below cannot be trusted"
fi

# Two greps, so the glob governs the recursive arm ALONE. The recursive arm
# also skips derived build output: whether the operator happens to have built
# recently must not change the answer, and a generated Info.plist under build/
# is a copy of the pbxproj's own settings rather than an independent source.
ats_hits="$(
  {
    grep -lE "$ATS_SYMBOLS" "$PBXPROJ" 2>/dev/null || true
    grep -rlE "$ATS_SYMBOLS" ios/ProxenosRoot --include='*.plist' \
      --exclude-dir=build --exclude-dir=xcuserdata 2>/dev/null || true
  } | sort -u
)"
# Reported, not hidden: the count is 0 today, and a reader who sees "0 committed
# plist(s)" knows the pbxproj arm is the whole check rather than assuming a
# plist somewhere was also cleared.
plists_scanned="$(find ios/ProxenosRoot -name '*.plist' \
  -not -path '*/build/*' -not -path '*/xcuserdata/*' | grep -c . || true)"

if [ -z "$ats_hits" ]; then
  pass "no App Transport Security exception (pbxproj + ${plists_scanned} committed plist(s))"
else
  bad "App Transport Security exception present"
  printf '%s\n' "$ats_hits" | while read -r m; do [ -n "$m" ] && note "$m"; done
fi

# --- 3. the signing paths are byte-unchanged --------------------------------
if ! git rev-parse --verify --quiet "$BASE_REF" >/dev/null; then
  bad "base ref '$BASE_REF' not found — pass one explicitly"
else
  merge_base="$(git merge-base HEAD "$BASE_REF")"
  if git diff --quiet "$merge_base" -- "${SIGNING_FILES[@]}"; then
    pass "the ${#SIGNING_FILES[@]} ceremony/signing files are byte-unchanged vs ${BASE_REF} (${merge_base:0:12})"
  else
    bad "ceremony/signing files changed vs ${BASE_REF} (${merge_base:0:12})"
    git diff --stat "$merge_base" -- "${SIGNING_FILES[@]}" | while read -r l; do note "$l"; done
  fi
fi

# --- 4. the origin is a single IMMUTABLE constant ---------------------------
# Checks 1-3 leave "one origin" a convention: a `var` holding it satisfies
# "one network-bearing file" while still letting any caller point the client
# elsewhere. Assert the declaration SHAPE, not just the file count.
origin_decls="$(grep -cE '^[[:space:]]*static let defaultBaseURL' "$APP_DIR/$EXPECTED_CLIENT" || true)"
mutable_origin="$(grep -nE '^[[:space:]]*var[[:space:]]+baseURL' "$APP_DIR/$EXPECTED_CLIENT" || true)"
https_literals="$(grep -oE '"https://[^"]+"' "$APP_DIR/$EXPECTED_CLIENT" | sort -u | grep -c . || true)"

if [ "$origin_decls" -eq 1 ] && [ -z "$mutable_origin" ] && [ "$https_literals" -eq 1 ]; then
  pass "the entitlement origin is one immutable build constant"
else
  bad "the entitlement origin is not a single immutable constant"
  [ "$origin_decls" -eq 1 ] || note "expected one 'static let defaultBaseURL', found $origin_decls"
  [ -z "$mutable_origin" ] || note "origin is mutable: $mutable_origin"
  [ "$https_literals" -eq 1 ] || note "expected one https:// literal, found $https_literals"
fi

# Informational: the ONE origin the app may reach, echoed so a reviewer sees
# the constant rather than trusting that it is still a constant.
origin="$(grep -oE 'https://[a-zA-Z0-9.-]+' "$APP_DIR/$EXPECTED_CLIENT" | head -1 || true)"
printf '\nentitlement origin: %s\n' "${origin:-<none found>}"
printf 'StoreKit is the second origin — OS-mediated, no app-level socket.\n'

exit "$fail"
