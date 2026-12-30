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
#      EntitlementClient.swift — checked over EVERY .swift file under the
#      target, recursively, plus a second pass over the synchronous-fetch
#      idioms that name no URLSession;
#   2. no App Transport Security exception anywhere — a build that could reach
#      a plaintext or otherwise-weakened origin defeats (1) by widening what
#      that one client may talk to;
#   3. the ceremony and signing files listed in SIGNING_FILES are UNCHANGED
#      BY TREE ENTRY (mode and blob) against the merge base, apart from the
#      exact transitions listed in APPROVED_CHANGES — the claim "the signing
#      paths were not touched" proven from git's entries rather than asserted
#      in a commit message. Each path is judged in three states, the commit
#      (HEAD), the index and the work tree (read by lstat, never through a
#      link, the path's own or a leading directory's; the executable bit is
#      the one git would record, under the checkout's core.fileMode), and so
#      is the cited commit's entry: a symlink, a mode change or anything that
#      is not a regular file is refused by name, and so is a signing path
#      that is not a regular file at the base while any state still holds
#      it (a repair passes only as a listed transition)
#      (owed/release-readiness/t9/56).
#      (The count is interpolated from the array at run time; it has drifted
#      in prose three times, so it is never written out here.)
#   4. the entitlement origin is ONE immutable constant PER RING: a single
#      `#if PROXENOS_RING_BETA / #else / #endif` block holding one declaration
#      per arm, each arm's literal equal to a pinned origin, `baseURL` exactly
#      their immutable alias, no other URL construction in the file, no
#      runtime configuration source in any file that names the client, and
#      the flag set by the app target's Beta configuration alone (which
#      carries the beta bundle id);
#   5. the product ids are pinned per ring the same way, and agree with each
#      ring's compose file and with Proxenos.storekit;
#   6. the app hands the system EXACTLY two URLs, the pinned policy links
#      (App Review 3.1.2 and 5.1.1(i)), and only from SubscriptionView.swift — checked over
#      EVERY .swift file under the target for the idioms that give a URL to
#      Safari, a web view or another app: a hand-off opens no app-level
#      socket, so check 1 cannot see one, yet it is still the app sending the
#      user somewhere;
#   7. exactly one file asks Apple for the person's age range, and it is
#      AgeCheck.swift: a system query of its own, asked only before the first
#      root.
#
# Checks 3 to 7 are proven to still FAIL on injected violations by
# ios/tools/test-assert-bounded-egress.sh (the P23 rule: an edit to a check is
# not trusted until it is shown to fire).
#
# CI's `agent-hooks` job runs the harness above, on fixture repos, and, as its
# last step (unless the run is cancelled, so no earlier failure skips it),
# this script on the real tree against the event's own base (a pull request's
# base tip, a queue entry's base, a push's before-sha when preflight runs the
# lanes on a main push; a full-history checkout, owed/release-readiness/t9/23).
# A hand run passes the base as its argument.
#
# HONEST LIMIT: it is a tripwire for accidental widening, not a sandbox:
# checks 4 and 5 grep for the SHAPE of an honest client (one origin per ring,
# one request site, one session call that refuses redirects, the flag in one
# place), and Swift can spell a deliberate evasion more ways than a grep can
# list. Resisting a deliberate evasion is the reviewer's job on any change to
# EntitlementClient.swift, Subscription.swift or the pbxproj — including a
# runtime read routed through a helper in a file that never
# names the client, which no grep here can see. Check 6 is the same kind of
# tripwire: it lists the hand-off SPELLINGS an honest view would use, and
# confines the quoted URL literals any of them could be fed, so a `typealias`
# for Link, a call split across lines, a URL that never appears as one
# `"…://…"` literal (assembled from pieces, URLComponents, read at run time)
# handed to a ShareLink or a share sheet (the artifact export path,
# deliberately not matched), or a hand-off reached through a helper in
# another module is the reviewer's. And CI runs the PR's
# own copy of this script, so a PR that edits it (a check, SIGNING_FILES or
# APPROVED_CHANGES) is judged by its own edit: review of ios/tools/ is the
# guard (rr-t9-23-12; a GitHub-side guard is owed/release-readiness/t9/24).
#
# Usage: ios/tools/assert-bounded-egress.sh [base-ref]     (default: main)
#   The base ref is the FIRST ARGUMENT, never an environment variable: a
#   sub-PR into an integration branch passes that branch (for example
#   origin/release-readiness/beta-2), or check 3 compares against main.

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
  # CeremonyEngine.sign rests on its signers() to refuse an epoch signed before.
  "$APP_DIR/SignedFiles.swift"
)

# The approved exceptions to check 3, one per signing-file change a human
# approved: `<path> <blob at the base> <blob after> <commit holding the blob
# after>`. A changed signing file passes only when its exact (base blob, new
# blob) pair is listed AND the cited commit (a full 40-hex commit id) holds
# that new blob at that path as a regular file in the base's mode, or 100644
# when the base's entry is not a regular file (check 3 also refuses a
# symlink, a mode change or any other non-regular entry, in the commit, the
# index or the work tree);
# any other byte still FAILs, and a listed pair whose base blob is gone simply
# never matches again. Adding an entry is reviewed like editing SIGNING_FILES.
# A deletion cannot be listed (there is no new blob to hold): removing a
# signing file means editing SIGNING_FILES, reviewed the same way.
# A ruled edit lands as two commits: the edit, then its entry (a commit cannot
# cite itself). It needs one entry per base it is compared against: the
# sub-PR's base, and later main's blob if that differs at the beta -> main
# merge.
APPROVED_CHANGES=(
  # 55c113b2 (member-cert validity 30 -> 90 days, future/0130): the one
  # enumerated expected FAIL for the beta -> main merge. The base blob is
  # main's after its own edit, 313d8f5a (release-readiness T3), and the new
  # blob is that plus 55c113b2's one line, as first merged in 924c3c3c.
  # Since #859 beta's blob is 694ccf8b (8aed2581, below), so the beta ->
  # main merge compares main's d996a624 with 694ccf8b, which the last entry
  # below covers; this one no longer matches that merge.
  "$APP_DIR/CeremonyEngine.swift d996a624f3215002fafb4acb7a46c7554aff4c9b 2e0c762445555a9cebc9e5710e95a155dc511a02 924c3c3ccb764f4a4483e5444a02332f953c879a"
  # e94350c3 (the keyless change, phone-side compose S2 PR 1): a member may
  # hold no capability key. The operator approved this exact diff by name
  # (rr-s2-c-approve-1; the plan's items 1-9, rr-keyless-approval-1). Base
  # blobs are beta-2's at 23c65fc9.
  "$APP_DIR/CeremonyRequest.swift 474b1c3837982a1f65d7e294cacbbf7a3b12f6ca 2252f1adc7f08fb46873d1b3223896cfdc111187 e94350c304ee40d82cb656d92149b3dbf8d3c651"
  "$APP_DIR/CeremonyEngine.swift 2e0c762445555a9cebc9e5710e95a155dc511a02 6b6e47f617991267b1855d695289e1041ee73f60 e94350c304ee40d82cb656d92149b3dbf8d3c651"
  # 23d2e1cf (#859's review): the mint comment reworded, three comment
  # lines, approved by name (rr-859-comment-1). Its blob listed against this
  # PR's base, beta-2's 2e0c7624, and against main's, d996a624 (55c113b2's
  # base, above), for the beta -> main merge (rr-859-guard-1). The request
  # file needs no entry: main's blob equals beta-2's base, 474b1c38.
  "$APP_DIR/CeremonyEngine.swift 2e0c762445555a9cebc9e5710e95a155dc511a02 77d8da51094c2342d5a451f87fe573b361319558 23d2e1cfb4e9ed1dd80c1ad57c2e79acb65bba91"
  "$APP_DIR/CeremonyEngine.swift d996a624f3215002fafb4acb7a46c7554aff4c9b 77d8da51094c2342d5a451f87fe573b361319558 23d2e1cfb4e9ed1dd80c1ad57c2e79acb65bba91"
  # 8aed2581 (#859's delta review): the mint comment's last three lines
  # replaced by five, approved by name (rr-859-comment-2). Listed against
  # beta-2's base, 2e0c7624, and main's, d996a624, as above; the two
  # 77d8da51 entries above stay as history and no longer match.
  "$APP_DIR/CeremonyEngine.swift 2e0c762445555a9cebc9e5710e95a155dc511a02 694ccf8b0f7b5f4c7efbd4c977b9960b923e1622 8aed2581e52ecc9934bfab5e78e545b9b96b98eb"
  "$APP_DIR/CeremonyEngine.swift d996a624f3215002fafb4acb7a46c7554aff4c9b 694ccf8b0f7b5f4c7efbd4c977b9960b923e1622 8aed2581e52ecc9934bfab5e78e545b9b96b98eb"
  # 0dd2eb22 (approved): the request decode runs mint's relay input rule
  # through the shim. The request file is also listed against main's blob.
  "$APP_DIR/MeshCertFFI.swift 11808097e262a26bbffcda5256a47673056ae878 d156d9b6ba38f2601c415c2438c5f2c729b4b10e 0dd2eb2288d7797684c82b7f553b8b1264c7bf51"
  "$APP_DIR/CeremonyRequest.swift 2252f1adc7f08fb46873d1b3223896cfdc111187 41b08e98c790cb8dcb56925a351ee27f9145b2d6 0dd2eb2288d7797684c82b7f553b8b1264c7bf51"
  "$APP_DIR/CeremonyRequest.swift 474b1c3837982a1f65d7e294cacbbf7a3b12f6ca 41b08e98c790cb8dcb56925a351ee27f9145b2d6 0dd2eb2288d7797684c82b7f553b8b1264c7bf51"
  # d8a93fc2 (approved): the request decode calls mint's relay set rule
  # through the shim; the phone's own URL key and duplicate checks go.
  # Listed against beta-2's base and main's, as above; the three 0dd2eb22
  # entries above stay as history and no longer match.
  "$APP_DIR/MeshCertFFI.swift 11808097e262a26bbffcda5256a47673056ae878 6620a74cba75cb9af302c53a1aa13e40640818ea d8a93fc23483dc945a2a05171c6c93b477ccef91"
  "$APP_DIR/CeremonyRequest.swift 2252f1adc7f08fb46873d1b3223896cfdc111187 12232e8f63a2a4276192762388c54ed8773a40c0 d8a93fc23483dc945a2a05171c6c93b477ccef91"
  "$APP_DIR/CeremonyRequest.swift 474b1c3837982a1f65d7e294cacbbf7a3b12f6ca 12232e8f63a2a4276192762388c54ed8773a40c0 d8a93fc23483dc945a2a05171c6c93b477ccef91"
  # The keychain name becomes systems.proxenos.Root, approved by name
  # (rr-operator-root-keychain-3).
  "$APP_DIR/SecureEnclaveSigner.swift a95070e4984648daf4ad4656fa616ae0fc949fc9 b65e8dcceacb8c641ad663fb6a9fa772b7901726 ccca3a9f85049c590dbbb16c533644c5c65d8e9a"
  "$APP_DIR/Baseline.swift 058c508557639ace5070b7cf0c839e54b27da850 472cdff447b1de75e231fb77f062058af2e5dcd0 ccca3a9f85049c590dbbb16c533644c5c65d8e9a"
  # The moving code is out again, approved by name (rr-operator-root-keychain-3).
  "$APP_DIR/SecureEnclaveSigner.swift b65e8dcceacb8c641ad663fb6a9fa772b7901726 2176960b17cf459c107fc65e9c6fc9b8618ba720 e2c8122a2a130078ac91729db78c5555c8849721"
  # A signing works from what its review showed (approved by name).
  "$APP_DIR/CeremonyEngine.swift 694ccf8b0f7b5f4c7efbd4c977b9960b923e1622 78f97506339b224697e7716698cebad39eed76d7 ba99ae6fb673fd2b06961a2cc3604893707597db"
  "$APP_DIR/SecureEnclaveSigner.swift 2176960b17cf459c107fc65e9c6fc9b8618ba720 959a72d47a4fe709baf572dd367bfe94888a0f65 ba99ae6fb673fd2b06961a2cc3604893707597db"
  "$APP_DIR/Baseline.swift 472cdff447b1de75e231fb77f062058af2e5dcd0 06e92c305fe7a108607c9719bd9a6759670930a2 ba99ae6fb673fd2b06961a2cc3604893707597db"
  # Two of its messages say "now" (approved by name, rr-operator-settle-error-words-1).
  "$APP_DIR/SignedFiles.swift fb7058dc4eeeb06cef4e2511c25e00ff0bf5f7c4 464f3d4c5751394683061929508d7ce405295825 c600b849b59382a1e1221350a11e603a08706586"
  # A removed machine that comes back later is told (approved by name,
  # rr-operator-readd-later-1).
  "$APP_DIR/CeremonyEngine.swift 78f97506339b224697e7716698cebad39eed76d7 c16e0cb471fc766d10c221fdea0ec2b8195ac416 9a3337e7e5360485ae3d53e93fc72c3fa79e2a1f"
  "$APP_DIR/Baseline.swift 06e92c305fe7a108607c9719bd9a6759670930a2 65b15c4ca4d44402fd9854ef44013e97f5fc269d 9a3337e7e5360485ae3d53e93fc72c3fa79e2a1f"
  "$APP_DIR/MembershipDiff.swift b4eb4a197db6fa9c21e9539ef5ddf5614be73ed1 3c1e497eed1628165b689971447ab28f6c405dbf 9a3337e7e5360485ae3d53e93fc72c3fa79e2a1f"
  # The review names the last holder of a key (approved by name,
  # rr-operator-readd-later-3). The three entries above stay as history.
  "$APP_DIR/Baseline.swift 06e92c305fe7a108607c9719bd9a6759670930a2 44e2211be3ef569477b92f27841906674af17802 62ffb6c9a14776925912fc0a9960ecf28b433b7a"
  "$APP_DIR/CeremonyEngine.swift 78f97506339b224697e7716698cebad39eed76d7 9ce73206a03c1f8a0d9fe285333d3dbd9aeaf70e 62ffb6c9a14776925912fc0a9960ecf28b433b7a"
  "$APP_DIR/CeremonyRequest.swift 12232e8f63a2a4276192762388c54ed8773a40c0 6ea665cf437508a76668e5b0227e296a211d480e 62ffb6c9a14776925912fc0a9960ecf28b433b7a"
  "$APP_DIR/MembershipDiff.swift b4eb4a197db6fa9c21e9539ef5ddf5614be73ed1 f6577ad6641312c583ce7f7be91aa82d5f910123 62ffb6c9a14776925912fc0a9960ecf28b433b7a"
  # Two sentences that could contradict the line beside them are left out
  # (approved by name, rr-operator-readd-later-4).
  "$APP_DIR/CeremonyEngine.swift 78f97506339b224697e7716698cebad39eed76d7 1a925d189cc21bfddb1aef9bef2f282045d0dd8e 5858e2716efaab089527f8169f4a1de074126dc0"
  "$APP_DIR/MembershipDiff.swift b4eb4a197db6fa9c21e9539ef5ddf5614be73ed1 079db37c1625260bb34d4d3c5d0bf8a070dffeb3 5858e2716efaab089527f8169f4a1de074126dc0"
  # One message also fits a request prepared on the phone (approved by name,
  # rr-operator-3316-2).
  "$APP_DIR/CeremonyEngine.swift 1a925d189cc21bfddb1aef9bef2f282045d0dd8e cbb017b6b9abcaa556f864847223d44f20764a76 b76f30deac4e1063eb904603f57beb99879278ab"
)

# Every app-level way to open a socket. NSURLConnection and CFStream are long
# deprecated and would never be reached for by new code, which is exactly why
# they belong here. `CFURL` joins them for the same reason: the C-level URL
# loading surface spells nothing else on this list.
NETWORK_SYMBOLS='URLSession|URLRequest|NWConnection|NWBrowser|NWListener|CFStream|NSURLConnection|Network\.framework|socket\(|CFURL'

# The synchronous-fetch idioms. For an http(s) URL these perform a real
# network fetch while naming no URLSession, so they matched none of the
# patterns above — that is the gap. They are NOT by themselves an egress
# finding, because they are also the ordinary way to read a local file, so
# they get their own check with an explicit allow-list rather than being
# folded into NETWORK_SYMBOLS (which would fail this repo today, on a file-URL
# read, and would then be relaxed by whoever hit it first).
AMBIGUOUS_FETCH_SYMBOLS='Data\(contentsOf:|String\(contentsOf:|NSData\(contentsOf:|NSString\(contentsOf:'

# Files permitted to use the idioms above, besides EXPECTED_CLIENT. Each was
# read and confirmed to pass a FILE url. This allow-list is safe precisely
# because every entry is also in SIGNING_FILES: check 3 fails on any edit to
# them, so "allowed here" cannot quietly become "and now it fetches https".
# A NEW file adopting the idiom is a FAIL that a human must justify.
FILE_URL_READERS='CeremonyRequest.swift'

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
# RECURSIVE. The original form globbed "$APP_DIR"/*.swift — one level deep —
# so the day someone groups Swift files into a subdirectory, every file in it
# leaves the scan entirely and this check keeps printing the same PASS. That
# is a wider hole than any missing symbol: it is silent, and it widens by
# itself rather than by anyone writing network code.
#
# The premise first, the same discipline check 2 already applies: a scan that
# walks the wrong paths, or a pattern that matches nothing, prints exactly the
# PASS a correct one does — and that PASS is quoted in commit bodies as
# evidence. So assert (a) that the pattern DOES match the file we know speaks
# the network, and (b) that the walk reaches at least every tracked .swift
# file under the target, before believing any count below.
swift_files="$(find "$APP_DIR" -name '*.swift' -not -path '*/build/*' 2>/dev/null || true)"
swift_scanned="$(printf '%s' "$swift_files" | grep -c . || true)"
swift_tracked="$(git ls-files "$APP_DIR" 2>/dev/null | grep -c '\.swift$' || true)"

if [ -f "$APP_DIR/$EXPECTED_CLIENT" ] \
  && grep -qE "$NETWORK_SYMBOLS" "$APP_DIR/$EXPECTED_CLIENT" 2>/dev/null; then
  note "self-test: the network-symbol pattern matches $EXPECTED_CLIENT"
else
  bad "self-test: the network-symbol pattern does NOT match $APP_DIR/$EXPECTED_CLIENT — either the file moved or the pattern is broken; the counts below cannot be trusted"
fi

if [ "$swift_tracked" -gt 0 ] && [ "$swift_scanned" -ge "$swift_tracked" ]; then
  note "self-test: the walk reached $swift_scanned .swift file(s) (>= $swift_tracked tracked)"
else
  bad "self-test: the walk reached $swift_scanned .swift file(s) but git tracks $swift_tracked under $APP_DIR — files are escaping the scan; the counts below cannot be trusted"
fi

matches="$(printf '%s\n' "$swift_files" | while read -r f; do
  [ -n "$f" ] && grep -lE "$NETWORK_SYMBOLS" "$f" 2>/dev/null
done || true)"
count="$(printf '%s' "$matches" | grep -c . || true)"

if [ "$count" -eq 1 ] && [ "$(basename "$matches")" = "$EXPECTED_CLIENT" ]; then
  pass "exactly one network-bearing file in $swift_scanned scanned: $EXPECTED_CLIENT"
else
  bad "expected exactly one network-bearing file ($EXPECTED_CLIENT); found $count in $swift_scanned scanned"
  printf '%s\n' "$matches" | while read -r m; do [ -n "$m" ] && note "$m"; done
fi

# --- 1b. the synchronous-fetch idioms are confined ---------------------------
# Same walk, second pattern, allow-list instead of a count: these idioms are
# legitimate on a file URL and lethal on an https one, and grep cannot tell
# them apart — so the assertion is WHICH files may contain them.
fetch_unexpected="$(printf '%s\n' "$swift_files" | while read -r f; do
  [ -n "$f" ] || continue
  grep -qE "$AMBIGUOUS_FETCH_SYMBOLS" "$f" 2>/dev/null || continue
  b="$(basename "$f")"
  [ "$b" = "$EXPECTED_CLIENT" ] && continue
  printf '%s\n' "$FILE_URL_READERS" | tr ' ' '\n' | grep -qx "$b" && continue
  printf '%s\n' "$f"
done || true)"

if [ -z "$fetch_unexpected" ]; then
  pass "synchronous-fetch idioms confined to $EXPECTED_CLIENT + the file-url readers ($FILE_URL_READERS)"
else
  bad "synchronous-fetch idiom in a file that is neither $EXPECTED_CLIENT nor an allow-listed file-url reader"
  printf '%s\n' "$fetch_unexpected" | while read -r m; do [ -n "$m" ] && note "$m"; done
fi

# --- 2. no ATS exception ----------------------------------------------------
# The app generates its Info.plist from build settings
# (GENERATE_INFOPLIST_FILE = YES) and adds the keys of the committed one, so an
# exception could live in the pbxproj or in a plist: both are checked.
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
# Reported, not hidden: how many plists git tracks, beside the pbxproj. It is 2
# today: the app's Info.plist and the Settings bundle's Root.plist. Counted from
# git and not from disk, because build-ios.sh generates one more there, which is
# not committed. The grep above reads that one too.
plists_committed="$(git ls-files 'ios/ProxenosRoot/*.plist' | grep -c . || true)"

if [ -z "$ats_hits" ]; then
  pass "no App Transport Security exception (pbxproj + ${plists_committed} committed plist(s))"
else
  bad "App Transport Security exception present"
  printf '%s\n' "$ats_hits" | while read -r m; do [ -n "$m" ] && note "$m"; done
fi

# --- 3. the signing paths are unchanged by tree entry -----------------------
# Every entry is "<mode> <blob>": a mode git records (100644, 100755, 120000,
# 160000, 040000 for a directory), or `unmerged` / `other`, and the blob, or
# `-` where there is none. An absent path is "none none".
# A git failure is never read as an absent entry: each helper returns
# non-zero when its git call fails, and every caller captures it in a plain
# assignment, so the failure stops the script (set -e) as the old captured
# `git diff` did. (bash clears errexit inside a command substitution, so the
# `|| return 1` is what carries the failure out.)
tree_entry() {    # <commit> <path>
  local line m o
  line="$(git ls-tree "$1" -- "$2")" || return 1
  if [ -z "$line" ]; then echo "none none"; return; fi
  read -r m _ o _ <<<"$line"
  echo "$m $o"
}
index_entry() {   # <path>: one stage-0 entry at exactly that path, or not single
  local lines m o s p n
  lines="$(git ls-files -s -- "$1")" || return 1
  if [ -z "$lines" ]; then echo "none none"; return; fi
  n="$(printf '%s\n' "$lines" | wc -l | tr -d ' ')"
  IFS=$'\t' read -r m p <<<"$lines"
  read -r m o s <<<"$m"
  if [ "$p" != "$1" ]; then echo "040000 -"
  elif [ "$n" -ne 1 ] || [ "$s" != 0 ]; then echo "unmerged -"
  else echo "$m $o"; fi
}
# The work tree is read by lstat, and no link is followed: each leading
# directory below the repository root is checked first (a symlinked one is
# refused as `dirlink <dir>`), then the path itself. A symlink's blob is its
# target text, as git stores it (`git hash-object <path>` would follow the
# link). The command substitution drops trailing newlines from the target,
# both ways: a target ending in a newline reads as changed, and a retarget
# that only adds trailing newlines reads as the base's blob, so it goes
# unnamed while the base note still refuses it. A regular file's mode is
# the one `git add` would record. Under core.fileMode=false git ignores the
# work tree's bit and keeps the index entry's regular mode, else 100644, so
# that is what is read. Otherwise it is the owner's bit (S_IXUSR), read with
# `find -perm -u+x`, not `test -x`, which asks whether this user may execute
# it.
worktree_entry() {   # <path>, repo-relative; <the index entry's mode>
  local rest="$1" dir="" comp x
  while [ "${rest#*/}" != "$rest" ]; do
    comp="${rest%%/*}"
    rest="${rest#*/}"
    dir="${dir:+$dir/}$comp"
    if [ -L "$dir" ]; then echo "dirlink $dir"; return 0; fi
  done
  if [ -L "$1" ]; then
    x="$(readlink "$1")" || return 1
    printf '120000 '
    printf '%s' "$x" | git hash-object --stdin || return 1
  elif [ -f "$1" ]; then
    if [ "$file_mode" = false ]; then
      case "$2" in
        100644|100755) printf '%s ' "$2" ;;
        *) printf '100644 ' ;;
      esac
    else
      x="$(find "$1" -prune -perm -u+x)" || return 1
      if [ -n "$x" ]; then printf '100755 '; else printf '100644 '; fi
    fi
    git hash-object "$1" || return 1
  elif [ -d "$1" ]; then echo "040000 -"
  elif [ -e "$1" ]; then echo "other -"
  else echo "none none"; fi
}
in_list() {   # <needle> [items...]
  local needle="$1" x
  shift
  for x in "$@"; do [ "$x" = "$needle" ] && return 0; done
  return 1
}
# Judges one state's entry of $f against its base entry ($base_mode,
# $base_blob; a regular file must keep $want_mode). Appends to refusals,
# unapproved and approved_seen.
judge_entry() {   # <state> <mode> <blob>
  local state="$1" mode="$2" blob="$3" entry a_path a_from a_to a_commit a_extra cited c_mode c_blob held_by="" cited_note=""
  [ "$mode $blob" = "$base_mode $base_blob" ] && return 0
  case "$mode" in
    none)
      unapproved_in "$state" absent
      return 0 ;;
    120000)
      refusals+=("$f: a symlink (mode 120000) in $state, not a regular file")
      return 0 ;;
    dirlink)
      refusals+=("$f: its directory $blob is a symlink in $state")
      return 0 ;;
    100644|100755) ;;
    unmerged)
      refusals+=("$f: not a regular file in $state (unmerged index entry)")
      return 0 ;;
    *)
      refusals+=("$f: not a regular file in $state ($mode)")
      return 0 ;;
  esac
  if [ "$mode" != "$want_mode" ]; then
    refusals+=("$f: mode $want_mode -> $mode in $state")
    return 0
  fi
  # The ${…+…} form: macOS's /bin/bash 3.2 calls an empty array unbound
  # under set -u.
  for entry in ${APPROVED_CHANGES[@]+"${APPROVED_CHANGES[@]}"}; do
    read -r a_path a_from a_to a_commit a_extra <<<"$entry"
    [ "$a_path" = "$f" ] && [ "$a_from" = "$base_blob" ] && [ "$a_to" = "$blob" ] && [ -z "$a_extra" ] \
      && [[ $a_commit =~ ^[0-9a-f]{40}$ ]] && git cat-file -e "$a_commit^{commit}" 2>/dev/null || continue
    cited="$(tree_entry "$a_commit" "$f")"   # a plain assignment: a failing git stops here
    read -r c_mode c_blob <<<"$cited"
    [ "$c_blob" = "$blob" ] || continue
    if [ "$c_mode" != "$want_mode" ]; then
      cited_note="$f: approved transition ${base_blob:0:12} -> ${blob:0:12} is cited to ${a_commit:0:12}, whose entry is mode $c_mode, not $want_mode"
      continue
    fi
    held_by="$a_commit"
    break
  done
  if [ -n "$held_by" ]; then
    if ! in_list "$f $base_blob $blob" ${approved_seen[@]+"${approved_seen[@]}"}; then
      approved_seen+=("$f $base_blob $blob")
      pass "approved signing-file transition: $f ${base_blob:0:12} -> ${blob:0:12} (held by ${held_by:0:12})"
    fi
  elif [ -n "$cited_note" ]; then
    in_list "$cited_note" ${refusals[@]+"${refusals[@]}"} || refusals+=("$cited_note")
  else
    unapproved_in "$state" "${blob:0:12}"
  fi
}
# Records $f as changed outside the approved transitions in one state, with a
# note naming the base blob and that state's blob (or `absent`).
unapproved_in() {   # <state> <shown blob>
  local from=absent
  [ "$base_blob" = none ] || from="${base_blob:0:12}"
  refusals+=("$f: $from -> $2 in $1 is not an approved transition")
  in_list "$f" ${unapproved[@]+"${unapproved[@]}"} || unapproved+=("$f")
}
if ! git rev-parse --verify --quiet "$BASE_REF" >/dev/null; then
  bad "base ref '$BASE_REF' not found — pass one explicitly"
else
  merge_base="$(git merge-base HEAD "$BASE_REF")"
  # git's own policy for the work tree's executable bit. Unset (exit 1) is
  # git's default, true; any other failure stops the script.
  file_mode="$(git config --type=bool --get core.fileMode)" || {
    [ $? -eq 1 ] || exit 1
    file_mode=true
  }
  refusals=()
  unapproved=()
  approved_seen=()
  # Every listed path, not only those a diff names: the judgement does not
  # rest on `git diff`.
  for f in "${SIGNING_FILES[@]}"; do
    # Plain assignments, never `read <<<"$(…)"`: a failing helper stops the
    # script here rather than look like an absent path.
    e="$(tree_entry "$merge_base" "$f")"
    read -r base_mode base_blob <<<"$e"
    # A signing path is a regular file. One that is not at the base is
    # already a breach: a state still holding that entry's mode is
    # unrepaired, and any unrepaired state refuses the base once, by name;
    # one whose blob also differs from the base's (a retargeted symlink, a
    # moved gitlink) is named as that change too, where that state reads a
    # blob: a moved gitlink is named in the commit and the index, not in the
    # work tree, where a gitlink reads as a directory. Every other state is
    # judged, against 100644, so a repair passes only as a listed
    # transition from the base's blob.
    base_regular=true
    case "$base_mode" in
      100644|100755) want_mode="$base_mode" ;;
      none) want_mode=100644 ;;
      *) want_mode=100644; base_regular=false ;;
    esac
    unrepaired=false
    e="$(tree_entry HEAD "$f")"
    read -r m b <<<"$e"
    if [ "$base_regular" = false ] && [ "$m" = "$base_mode" ]; then
      unrepaired=true
      [ "$b" = - ] || [ "$b" = "$base_blob" ] \
        || refusals+=("$f: the base's non-regular entry ($base_mode) changed in the commit (HEAD): ${base_blob:0:12} -> ${b:0:12}")
    else judge_entry "the commit (HEAD)" "$m" "$b"; fi
    e="$(index_entry "$f")"
    read -r m b <<<"$e"
    index_mode="$m"
    if [ "$base_regular" = false ] && [ "$m" = "$base_mode" ]; then
      unrepaired=true
      [ "$b" = - ] || [ "$b" = "$base_blob" ] \
        || refusals+=("$f: the base's non-regular entry ($base_mode) changed in the index: ${base_blob:0:12} -> ${b:0:12}")
    else judge_entry "the index" "$m" "$b"; fi
    e="$(worktree_entry "$f" "$index_mode")"
    read -r m b <<<"$e"
    if [ "$base_regular" = false ] && [ "$m" = "$base_mode" ]; then
      unrepaired=true
      [ "$b" = - ] || [ "$b" = "$base_blob" ] \
        || refusals+=("$f: the base's non-regular entry ($base_mode) changed in the work tree: ${base_blob:0:12} -> ${b:0:12}")
    else judge_entry "the work tree" "$m" "$b"; fi
    [ "$unrepaired" = false ] || refusals+=("$f: not a regular file at the base ($base_mode)")
  done
  approved="${#approved_seen[@]}"
  if [ "${#refusals[@]}" -eq 0 ] && [ "$approved" -eq 0 ]; then
    pass "the ${#SIGNING_FILES[@]} ceremony/signing files are byte-unchanged vs ${BASE_REF} (${merge_base:0:12})"
  elif [ "${#refusals[@]}" -eq 0 ]; then
    pass "the ${#SIGNING_FILES[@]} ceremony/signing files are byte-unchanged vs ${BASE_REF} (${merge_base:0:12}) apart from $approved approved transition(s)"
  else
    bad "ceremony/signing files changed outside the approved transitions"
    for r in ${refusals[@]+"${refusals[@]}"}; do note "$r"; done
    if [ "${#unapproved[@]}" -gt 0 ]; then
      note "vs ${BASE_REF} (${merge_base:0:12}):"
      git diff --stat "$merge_base" -- "${unapproved[@]}" | while read -r l; do note "$l"; done
    fi
  fi
fi

# --- 4. the origin: one IMMUTABLE constant per ring ------------------------
# Checks 1-3 leave "one origin" a convention: a `var` holding it satisfies
# "one network-bearing file" while still letting any caller point the client
# elsewhere. Assert the declaration SHAPE, not just the file count.
#
# Rings are separate BUILDS, never a toggle (release-readiness R1,
# docs/future/0057): the `Beta` configuration sets PROXENOS_RING_BETA, and
# the one network-bearing file holds both literals in ONE
# `#if PROXENOS_RING_BETA / #else / #endif` block. This check was widened
# from "exactly one literal" to that shape, which is the change class that
# produced audit finding P23 (an assert adjusted until it could no longer
# fire) — so every clause below is proven to still FAIL on an injected
# violation by ios/tools/test-assert-bounded-egress.sh, which CI runs.
# Pinned here, not read from the tree: a check that learned its expected
# origins from the file it checks would accept any origin.
ORIGIN_PROD="https://entitlement.proxenos.systems"
ORIGIN_BETA="https://entitlement.beta.proxenos.systems"
RING_FLAG="PROXENOS_RING_BETA"
RING_DIRECTIVES="#if $RING_FLAG|#else|#endif"
# The one pbxproj line allowed to name the ring, in the app target's Beta
# configuration only.
BETA_FLAG_LINE="SWIFT_ACTIVE_COMPILATION_CONDITIONS = \"$RING_FLAG \$(inherited)\";"
# Every way a Swift file reads runtime configuration. Any of them in the
# network-bearing file would let an origin arrive from outside the build.
RUNTIME_SOURCES='Bundle|[Ii]nfoDictionary|ProcessInfo|UserDefaults|getenv'

# One record per line: `D <directive>` for every compilation directive in
# $1, and `<region> <line>` for every line matching the awk pattern $2, where
# region is 0 before the ring block, 1 in its #if arm, 2 in its #else arm and
# 3 after it. The regions mean something only when the directives are
# exactly RING_DIRECTIVES, which each caller asserts first.
ring_scan() {
  awk -v pat="$2" -v ifline="#if $RING_FLAG" '
    { t = $0; sub(/^[ \t]+/, "", t); sub(/[ \t]+$/, "", t) }
    t ~ /^#(if|elseif|else|endif)([^A-Za-z0-9_]|$)/ {
      print "D " t
      if (t == ifline && r == 0) r = 1
      else if (t == "#else" && r == 1) r = 2
      else if (t == "#endif" && r == 2) r = 3
      next
    }
    $0 ~ pat { print r + 0, $0 }
  ' "$1"
}

# The directive sequence as one `|`-joined string, for comparing against
# RING_DIRECTIVES.
directives_of() { printf '%s\n' "$1" | sed -n 's/^D //p' | paste -sd'|' -; }

# A whitespace/comma list as one sorted, space-joined line.
as_set() { printf '%s\n' "$1" | tr ', ' '\n\n' | sed '/^$/d' | sort -u | paste -sd' ' -; }

client="$APP_DIR/$EXPECTED_CLIENT"
why4=""
reason4() { why4="${why4}$*"$'\n'; }

origin_scan="$(ring_scan "$client" '(let|var)[ \t]+defaultBaseURL' 2>/dev/null || true)"
origin_directives="$(directives_of "$origin_scan")"
[ "$origin_directives" = "$RING_DIRECTIVES" ] \
  || reason4 "compilation directives in $EXPECTED_CLIENT are not exactly '#if $RING_FLAG / #else / #endif' (found: ${origin_directives:-none})"

origin_decls="$(printf '%s\n' "$origin_scan" | grep -v '^D ' | grep . || true)"
decl_shape='^[0-3] [[:space:]]*static let defaultBaseURL = URL\(string: "[^"]*"\)!$'
bad_shape="$(printf '%s\n' "$origin_decls" | grep . | grep -vE "$decl_shape" || true)"
[ -z "$bad_shape" ] \
  || reason4 "a defaultBaseURL declaration is not of the shape 'static let defaultBaseURL = URL(string: \"…\")!': $(printf '%s' "$bad_shape" | head -1 | cut -c3-)"
arm_if="$(printf '%s\n' "$origin_decls" | grep -c '^1 ' || true)"
arm_else="$(printf '%s\n' "$origin_decls" | grep -c '^2 ' || true)"
outside="$(printf '%s\n' "$origin_decls" | grep -cE '^[03] ' || true)"
[ "$outside" -eq 0 ] || reason4 "$outside defaultBaseURL declaration(s) outside the ring block"
[ "$arm_if" -eq 1 ] && [ "$arm_else" -eq 1 ] \
  || reason4 "expected one defaultBaseURL declaration per arm; the #if arm has $arm_if, the #else arm $arm_else"

arm_origin() { printf '%s\n' "$origin_decls" | grep "^$1 " | head -1 | grep -oE '"[^"]*"' | head -1 | tr -d '"' || true; }
beta_origin="$(arm_origin 1)"
prod_origin="$(arm_origin 2)"
[ "$beta_origin" = "$ORIGIN_BETA" ] \
  || reason4 "the $RING_FLAG arm's origin is '${beta_origin:-none}', expected the pinned beta origin $ORIGIN_BETA"
[ "$prod_origin" = "$ORIGIN_PROD" ] \
  || reason4 "the #else arm's origin is '${prod_origin:-none}', expected the pinned production origin $ORIGIN_PROD"

# Every quoted literal carrying a scheme, comments included: the two arms'
# declarations are the only places a URL may be spelled in this file.
url_literals="$(grep -oE '"[^"]*://[^"]*"' "$client" 2>/dev/null | grep -c . || true)"
[ "$url_literals" -eq 2 ] \
  || reason4 "expected exactly 2 quoted URL literals in $EXPECTED_CLIENT (one per arm), found $url_literals"

# The constants above are only half the property: requests are sent to
# `baseURL`, so it must be exactly the immutable alias of them. Any other
# spelling — a default from another type, no default (a caller supplies
# it), `var` under any modifier — would let the origin come from outside
# the ring block while every clause above still holds.
base_decls="$(grep -nE '(^|[^A-Za-z0-9_])(let|var)[[:space:]]+baseURL([^A-Za-z0-9_]|$)' "$client" || true)"
if [ "$(printf '%s\n' "$base_decls" | grep -c . || true)" -ne 1 ] \
  || ! printf '%s\n' "$base_decls" | grep -qE '^[0-9]+:[[:space:]]*let baseURL: URL = EntitlementClient\.defaultBaseURL$'; then
  reason4 "baseURL is not exactly 'let baseURL: URL = EntitlementClient.defaultBaseURL' (found: $(printf '%s' "$base_decls" | paste -sd';' - | cut -c1-160))"
fi

# A URL can be assembled without a literal holding "://" ("https:" +
# "//…", URLComponents), so the file may construct a URL only on the two
# declaration lines.
url_builds="$(grep -nE 'URL\(|URL\.init|\.init\(|URLComponents|NSURL|\.url[[:space:]]*=' "$client" | grep -vE '^[0-9]+:[[:space:]]*static let defaultBaseURL = URL\(string: "[^"]*"\)!$' || true)"
[ -z "$url_builds" ] \
  || reason4 "URL construction outside the ring block's declarations: $(printf '%s' "$url_builds" | head -1)"

# And where the request GOES: the client builds exactly one request, from
# baseURL, and hands it to exactly one session call. Without this, line
# `URLRequest(url: Mirror.url…)` with a third origin in a file that never
# names the client satisfies every clause above. Comment lines are skipped;
# a comment cannot carry code.
client_code="$(grep -nvE '^[[:space:]]*//' "$client" || true)"
request_sites="$(printf '%s\n' "$client_code" | grep -E 'URLRequest\(' || true)"
[ "$(printf '%s\n' "$request_sites" | grep -c . || true)" -eq 1 ] \
  && printf '%s\n' "$request_sites" | grep -qE '^[0-9]+:[[:space:]]*var request = URLRequest\(url: baseURL\.appendingPathComponent\(path\)\)$' \
  || reason4 "the request is not built exactly once as 'URLRequest(url: baseURL.appendingPathComponent(path))' (found: $(printf '%s' "$request_sites" | paste -sd';' - | cut -c1-160))"
# The session is a seam for the tests' stubs; what makes it harmless is that
# the one call carries RefuseRedirects as its task delegate, and that
# delegate refuses every redirect. URLSession otherwise follows a 3xx to any
# host, and a 307/308 re-sends the subscribe body there. So the lines naming
# the session are pinned as a SET, exactly these four, each once.
SESSION_LINES='var session: URLSession = .shared
return try await session.data(for: request, delegate: RefuseRedirects())
nonisolated final class RefuseRedirects: NSObject, URLSessionTaskDelegate, Sendable {
func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void) { completionHandler(nil) }'
session_sites="$(printf '%s\n' "$client_code" | grep -E 'URLSession|\.shared|session' | sed -E 's/^[0-9]+:[[:space:]]*//; s/[[:space:]]+$//' | sort || true)"
[ "$session_sites" = "$(printf '%s\n' "$SESSION_LINES" | sort)" ] \
  || reason4 "the session is not used exactly as pinned (the shared-session seam, one call carrying RefuseRedirects, the delegate refusing every redirect); found: $(printf '%s' "$session_sites" | paste -sd';' - | cut -c1-200)"

# The runtime-configuration ban covers every app file that names the
# client: one that builds or configures it is as able to feed it an origin.
# It reads CODE only — `//` and `///` lines, trailing `//` comments on lines
# with no string literal before them, and `/* … */` blocks are stripped —
# so a doc line saying "never read from Bundle.main" cannot trip it, and
# nobody is tempted to loosen the pattern to quiet one.
# LIMIT: a read through a helper in a file that never names the client is
# out of a grep's reach (the client would only see the helper's value);
# that is the reviewer's, per the header.
swift_code() {
  awk '{
    line = $0
    if (inblock) { i = index(line, "*/"); if (!i) next; line = substr(line, i + 2); inblock = 0 }
    while ((i = index(line, "/*"))) {
      rest = substr(line, i + 2); j = index(rest, "*/")
      if (j) line = substr(line, 1, i - 1) substr(rest, j + 2)
      else { line = substr(line, 1, i - 1); inblock = 1; break }
    }
    t = line; sub(/^[ \t]+/, "", t)
    if (substr(t, 1, 2) == "//") next
    k = index(line, "//")
    if (k && !index(substr(line, 1, k), "\"")) line = substr(line, 1, k - 1)
    print FNR ":" line
  }' "$1"
}
runtime_reads="$(find "$APP_DIR" -name '*.swift' -not -path '*/build/*' -exec grep -l 'EntitlementClient' {} + 2>/dev/null \
  | while read -r f; do swift_code "$f" | grep -E "$RUNTIME_SOURCES" | sed "s|^|$(basename "$f"):|"; done || true)"
[ -z "$runtime_reads" ] \
  || reason4 "a runtime configuration source in a file that names $EXPECTED_CLIENT: $(printf '%s' "$runtime_reads" | head -1)"

# The build side. The flag must be set by the app target's Beta
# configuration and nowhere else, and that configuration must carry the beta
# bundle id while Debug and Release carry production's. One awk pass over
# the pbxproj: the app target's configuration ids come from its
# XCConfigurationList, and every flag or bundle-id line is attributed to the
# XCBuildConfiguration block it sits in.
pbx_scan="$(awk -v exact="$BETA_FLAG_LINE" '
  /\/\* Build configuration list for PBXNativeTarget "ProxenosRoot" \*\/ = \{/ { inlist = 1; next }
  inlist && /^[ \t]*\};/ { inlist = 0; next }
  inlist && /^[ \t]*[0-9A-F]+ \/\* [A-Za-z]+ \*\/,/ { print "APP", $1, $3; next }
  /^[ \t]*[0-9A-F]+ \/\* [A-Za-z]+ \*\/ = \{$/ { cur = $1; next }
  /^[ \t]*\};/ { cur = ""; next }
  # A compilation-condition value, one line or an array over continuation
  # lines: any `$` but `$(inherited)` is a reference that could spell the
  # flag (`$(RING)`, `${RING}`).
  /^[ \t]*"?(SWIFT_ACTIVE_COMPILATION_CONDITIONS|OTHER_SWIFT_FLAGS)/ { cc = 1 }
  cc {
    v = $0; gsub(/\$\(inherited\)/, "", v)
    if (index(v, "$")) print "INDIRECT", NR ":" $0
    if ($0 ~ /;[ \t]*$/) cc = 0
  }
  # Every line naming the ring family. Only the exact BETA_FLAG_LINE SETS
  # it: GCC_PREPROCESSOR_DEFINITIONS, an [sdk=…] variant, an array element
  # or a misspelling mentions it without setting it for the device build.
  index($0, "PROXENOS_RING_") {
    t = $0; sub(/^[ \t]+/, "", t); sub(/[ \t]+$/, "", t)
    print "FLAG", (cur == "" ? "-" : cur), (t == exact ? 1 : 0)
  }
  /PRODUCT_BUNDLE_IDENTIFIER = / { v = $0; sub(/.*= /, "", v); sub(/;.*/, "", v); print "BID", cur, v }
' "$PBXPROJ" 2>/dev/null || true)"
app_config() { printf '%s\n' "$pbx_scan" | awk -v n="$1" '$1 == "APP" && $3 == n { print $2 }'; }
config_bid() { printf '%s\n' "$pbx_scan" | awk -v id="$1" '$1 == "BID" && $2 == id { print $3 }'; }
app_beta="$(app_config Beta)"
app_release="$(app_config Release)"
app_debug="$(app_config Debug)"
if [ -z "$app_beta" ] || [ -z "$app_release" ] || [ -z "$app_debug" ]; then
  reason4 "the app target's Debug, Release and Beta configurations were not all found in $PBXPROJ"
fi
flag_sets="$(printf '%s\n' "$pbx_scan" | awk '$1 == "FLAG" && $3 == 1 { print $2 }')"
flag_mentions="$(printf '%s\n' "$pbx_scan" | awk '$1 == "FLAG" && $3 == 0 { print $2 }')"
if [ -n "$app_beta" ] && [ "$(printf '%s\n' "$flag_sets" | grep -cx "$app_beta" || true)" -ne 1 ]; then
  reason4 "the app target's Beta configuration does not set $RING_FLAG (exactly: $BETA_FLAG_LINE)"
fi
stray_flags="$(printf '%s\n' "$flag_sets" | grep . | grep -vx "${app_beta:-none}" || true)"
[ -z "$stray_flags$flag_mentions" ] \
  || reason4 "$RING_FLAG appears outside the app target's Beta configuration, or there on a line that does not set it (pbxproj block(s): $(printf '%s %s' "$stray_flags" "$flag_mentions" | tr '\n' ' '))"
# Settings the scan above cannot see through: a per-SDK variant of the
# key (a device build can drop the flag the simulator build keeps), a
# build-setting reference that spells the flag indirectly, and an
# xcconfig layered under a configuration from anywhere on disk.
conditional_keys="$(grep -nE '"?SWIFT_ACTIVE_COMPILATION_CONDITIONS\[' "$PBXPROJ" || true)"
[ -z "$conditional_keys" ] \
  || reason4 "a conditional SWIFT_ACTIVE_COMPILATION_CONDITIONS[…] variant: $(printf '%s' "$conditional_keys" | head -1)"
indirect_flags="$(printf '%s\n' "$pbx_scan" | sed -n 's/^INDIRECT //p')"
[ -z "$indirect_flags" ] \
  || reason4 "a build-setting reference in a compilation-condition value (only \$(inherited) is allowed): $(printf '%s' "$indirect_flags" | head -1)"
base_configs="$(grep -n 'baseConfigurationReference' "$PBXPROJ" || true)"
[ -z "$base_configs" ] \
  || reason4 "a baseConfigurationReference (an xcconfig the flag scan does not read): $(printf '%s' "$base_configs" | head -1)"
[ -z "$app_beta" ] || [ "$(config_bid "$app_beta")" = "systems.proxenos.Root.beta" ] \
  || reason4 "the Beta configuration's bundle id is '$(config_bid "$app_beta")', expected systems.proxenos.Root.beta"
for c in "$app_release" "$app_debug"; do
  [ -z "$c" ] || [ "$(config_bid "$c")" = "systems.proxenos.Root" ] \
    || reason4 "configuration $c's bundle id is '$(config_bid "$c")', expected systems.proxenos.Root"
done

if [ -z "$why4" ]; then
  pass "the entitlement origin is one immutable constant per ring; $RING_FLAG is set only by the app target's Beta configuration"
else
  bad "the entitlement origin is not one immutable constant per ring"
  printf '%s' "$why4" | while read -r m; do [ -n "$m" ] && note "$m"; done
fi

# --- 5. the product ids are pinned per ring --------------------------------
# A product id is matched exactly by entitlementd, so the app's ids, the
# local StoreKit configuration and each ring's compose file must agree; a
# beta id compiled into a production build (or the reverse) binds purchases
# to the wrong ring. Same ring block as check 4, in Subscription.swift.
# compose.beta.yaml is the beta ring's own deployment (R3): absent is a
# FAIL, never a skip.
PRODUCTS_PROD="systems.proxenos.relay.yearly"
PRODUCTS_BETA="systems.proxenos.beta.relay.yearly"
SUBSCRIPTION="$APP_DIR/Subscription.swift"
STOREKIT="$APP_DIR/Proxenos.storekit"
COMPOSE_PROD="ee/crates/proxenos-entitlementd/compose.yaml"
COMPOSE_BETA="ee/crates/proxenos-entitlementd/compose.beta.yaml"
why5=""
reason5() { why5="${why5}$*"$'\n'; }

product_scan="$(ring_scan "$SUBSCRIPTION" '(let|var)[ \t]+productIDs|"systems[.]proxenos[.]' 2>/dev/null || true)"
product_directives="$(directives_of "$product_scan")"
[ "$product_directives" = "$RING_DIRECTIVES" ] \
  || reason5 "compilation directives in Subscription.swift are not exactly '#if $RING_FLAG / #else / #endif' (found: ${product_directives:-none})"
product_decls="$(printf '%s\n' "$product_scan" | grep -E '^[0-3] .*(let|var)[[:space:]]+productIDs' || true)"
[ "$(printf '%s\n' "$product_decls" | grep -cE '^[12] [[:space:]]*static let productIDs = \[' || true)" -eq 2 ] \
  && [ "$(printf '%s\n' "$product_decls" | grep -c . || true)" -eq 2 ] \
  && [ "$(printf '%s\n' "$product_decls" | cut -c1 | sort -u | paste -sd' ' -)" = "1 2" ] \
  || reason5 "expected one 'static let productIDs = [' per arm and none elsewhere"
arm_products() { as_set "$(printf '%s\n' "$product_scan" | grep "^$1 " | grep -oE '"systems[.]proxenos[.][^"]*"' | tr -d '"' || true)"; }
[ -z "$(arm_products 0)$(arm_products 3)" ] \
  || reason5 "a product id literal outside the ring block: $(arm_products 0) $(arm_products 3)"
[ "$(arm_products 1)" = "$PRODUCTS_BETA" ] \
  || reason5 "the $RING_FLAG arm's product ids are '$(arm_products 1)', expected the pinned beta list '$PRODUCTS_BETA'"
[ "$(arm_products 2)" = "$PRODUCTS_PROD" ] \
  || reason5 "the #else arm's product ids are '$(arm_products 2)', expected the pinned production list '$PRODUCTS_PROD'"

# A product id compiled anywhere else (a SwiftUI ProductView(id:), a second
# Product.products(for:)) escapes the ring block. The one other
# `systems.proxenos.` literal the app holds is the keychain service name. It is
# spelt like the production bundle id, so that id passes here too; the beta
# id does not (the closing quote).
stray_ids="$(find "$APP_DIR" -name '*.swift' -not -path '*/build/*' ! -name Subscription.swift -exec grep -noE '"systems[.]proxenos[.][^"]*"' {} + 2>/dev/null \
  | grep -v ':"systems.proxenos.Root"$' || true)"
[ -z "$stray_ids" ] \
  || reason5 "a systems.proxenos. literal outside Subscription.swift that is not the keychain service name: $(printf '%s' "$stray_ids" | head -1)"

compose_products() {
  [ -f "$1" ] || { printf '<absent>'; return; }
  as_set "$(grep -E '^[[:space:]]*PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS:' "$1" | sed 's/^[^:]*:[[:space:]]*//' | tr -d '"' || true)"
}
[ "$(compose_products "$COMPOSE_PROD")" = "$PRODUCTS_PROD" ] \
  || reason5 "compose.yaml's product ids are '$(compose_products "$COMPOSE_PROD")', expected '$PRODUCTS_PROD'"
[ "$(compose_products "$COMPOSE_BETA")" = "$PRODUCTS_BETA" ] \
  || reason5 "compose.beta.yaml's product ids are '$(compose_products "$COMPOSE_BETA")', expected '$PRODUCTS_BETA'"
storekit_products="$(as_set "$(grep -oE '"productID"[[:space:]]*:[[:space:]]*"[^"]*"' "$STOREKIT" 2>/dev/null | sed 's/.*:[[:space:]]*//' | tr -d '"' || true)")"
[ "$storekit_products" = "$PRODUCTS_PROD" ] \
  || reason5 "Proxenos.storekit's product ids are '$storekit_products', expected '$PRODUCTS_PROD'"

if [ -z "$why5" ]; then
  pass "the product ids are pinned per ring and match both compose files and Proxenos.storekit"
else
  bad "the product ids are not pinned per ring"
  printf '%s' "$why5" | while read -r m; do [ -n "$m" ] && note "$m"; done
fi

# --- 6. system URL hand-offs: the two policy links, from one file -----------
# A SwiftUI Link (or openURL, or a Safari view) hands a URL to the system:
# the app opens no socket, so checks 1 and 4 cannot see it, and without
# this check any view could start sending the user to a new origin with CI
# green. The rule: SubscriptionView.swift's two policy links (App Review
# 3.1.2 and 5.1.1(i)) are the only hand-offs, and they name exactly the URLs below.
# Pinned here, not read from the tree, for check 4's reason: a check that
# learned its expected URLs from the file it checks would accept any URL.
POLICY_TERMS="https://www.proxenos.systems/terms/"
POLICY_PRIVACY="https://www.proxenos.systems/privacy/"
SUBSCRIPTION_VIEW="$APP_DIR/SubscriptionView.swift"
# Every spelling of a hand-off this check knows, each for its own reason:
#   Link(…)              SwiftUI's link, also as `SwiftUI.Link(` or with an
#                        explicit `<Label>`; the leading boundary keeps
#                        NavigationLink (in-app navigation) and ShareLink
#                        (the signed-artifact export path, files only) out;
#   openURL|OpenURLAction the SwiftUI environment action and its type, and the
#                        deprecated UIApplication/NSWorkspace `openURL(`;
#                        `onOpenURL` (inbound) and `canOpenURL` (a probe)
#                        are spelt with a capital O and stay out;
#   .open(               UIApplication.shared.open(, NSWorkspace.shared.open(,
#                        an extension context's open(, or any of them through
#                        a stored reference: no other `.open(` exists in the
#                        app, so the method name alone is matched (here and
#                        below, a call allows whitespace before its `(`, as
#                        Swift does);
#   SFSafariViewController|SafariServices   the in-app Safari sheet, by type
#                        or by its module;
#   ASWebAuthenticationSession             the system web sign-in sheet;
#   WKWebView|WebKit|WebView(|WebPage      a web view, by UIKit type, by the
#                        module (which every web view needs), or by the
#                        SwiftUI WebView / WebPage spellings;
#   ](scheme: ](<scheme: a Markdown link inside a string: Text and
#                        AttributedString(markdown:) render it tappable and
#                        hand it to openURL with no other token on the line
#                        (a colon followed by space or `)` is a Swift argument
#                        label after a subscript, `a[0](label: x)`, and stays
#                        out);
#   <scheme:             a Markdown autolink, `<https://…>`, rendered the same
#                        way; a colon followed by space or `>` is a generic
#                        constraint (`<T: View>`) and stays out;
#   .link                an attributed string's link attribute, set by hand
#                        (`.linkColor` and the like stay out);
#   LPLinkView|LinkPresentation   a rich link preview, tappable, by type or by
#                        its module;
#   dataDetectorTypes    a text or web view told to turn URLs in its text into
#                        tappable links.
# Comments are matched too, as check 4's URL-literal count does: stripping
# them is a parser of its own and an evasion surface, and a comment that
# trips this is reworded rather than the pattern relaxed.
HANDOFF_SYMBOLS='(^|[^A-Za-z0-9_])Link[[:space:]]*(<[^>]*>)?[[:space:]]*\(|openURL|OpenURLAction|\.open[[:space:]]*\(|SFSafariViewController|SafariServices|ASWebAuthenticationSession|WKWebView|WebKit|WebView[[:space:]]*\(|WebPage|[]]\(<?[A-Za-z][A-Za-z0-9+.-]*:[^[:space:])>]|<[A-Za-z][A-Za-z0-9+.-]*:[^[:space:]>]|\.link([^A-Za-z0-9_]|$)|LPLinkView|LinkPresentation|dataDetectorTypes'
# The files that may hold a quoted URL literal (`"…://…"`, comments
# included), as paths relative to $APP_DIR and compared whole, so a
# same-named file in a subdirectory is not exempt. A literal is a hand-off
# one edit away, and the one spelling every hand-off above can be fed that
# this check can see in any file; each entry is safe because another clause
# already pins its literals:
#   EntitlementClient.swift  exactly the two ring origins (check 4);
#   SubscriptionView.swift   exactly the two policy URLs (this check, below);
#   CeremonyRequest.swift    one interpolated URL the request parser builds
#                            for display (`"https://\(host…)…"`); it is in
#                            SIGNING_FILES, so check 3 freezes its bytes.
#   ProxenosRelay.swift      exactly the beta relay's address (this check,
#                            below): the app signs it and never opens it.
# A NEW file holding a literal is a FAIL that a human must justify.
URL_LITERAL_HOLDERS='EntitlementClient.swift SubscriptionView.swift CeremonyRequest.swift ProxenosRelay.swift'
# The relay that a build can add: every quoted text of that file, in order (the
# relay's name, its address, its region, the coordinator's id), all in the
# beta arm. The production build names no relay while it offers no access.
PROXENOS_RELAY="$APP_DIR/ProxenosRelay.swift"
RELAY_BETA="usw1-1 https://usw1-1.relay.beta.proxenos.systems us-west 7b430383ad6895d193f66ac4db41475e51c36ddd946819f8a93cc1f44b34823b"
# The one shape a policy-link site may take; the destination is then compared
# against the pinned pair.
POLICY_LINK_SHAPE='^[0-9]+:[[:space:]]*Link\("[^"]*", destination: URL\(string: "[^"]*"\)!\)$'
why6=""
reason6() { why6="${why6}$*"$'\n'; }

# The premise first, as check 1's: a pattern that matches nothing prints the
# PASS a correct one does.
if [ -f "$SUBSCRIPTION_VIEW" ] && grep -qE "$HANDOFF_SYMBOLS" "$SUBSCRIPTION_VIEW" 2>/dev/null; then
  note "self-test: the hand-off pattern matches $(basename "$SUBSCRIPTION_VIEW")"
else
  bad "self-test: the hand-off pattern does NOT match $SUBSCRIPTION_VIEW — either the file moved or the pattern is broken; the counts below cannot be trusted"
fi

# Every other file: no hand-off at all, and no URL literal outside the
# holders. Compared by PATH, not basename, so a second SubscriptionView.swift
# in a subdirectory is not exempt. The path is prefixed by printf, never
# spliced into a sed program: a `|`, `&` or `\` in a file name would turn
# the substitution into an error or a rewrite, and the hit would vanish.
# One note per offending file and clause (its first hit), so a reviewer sees
# them all.
while IFS= read -r f; do
  [ -n "$f" ] || continue
  rel="${f#"$APP_DIR"/}"
  if [ "$f" != "$SUBSCRIPTION_VIEW" ]; then
    hit="$(grep -nE "$HANDOFF_SYMBOLS" "$f" 2>/dev/null | head -1 || true)"
    [ -z "$hit" ] \
      || reason6 "a system URL hand-off outside $(basename "$SUBSCRIPTION_VIEW"): $(printf '%s:%s' "$rel" "$hit" | cut -c1-160)"
  fi
  printf '%s\n' "$URL_LITERAL_HOLDERS" | tr ' ' '\n' | grep -qxF -- "$rel" && continue
  hit="$(grep -nE '"[^"]*://[^"]*"' "$f" 2>/dev/null | head -1 || true)"
  [ -z "$hit" ] \
    || reason6 "a quoted URL literal outside the allow-listed URL holders: $(printf '%s:%s' "$rel" "$hit" | cut -c1-160)"
done <<<"$swift_files"

# SubscriptionView.swift: exactly two sites, each a Link of the one shape to
# a pinned URL. Counted as matches, not lines, so two hand-offs on one line
# count twice.
sv_sites="$(grep -oE "$HANDOFF_SYMBOLS" "$SUBSCRIPTION_VIEW" 2>/dev/null | grep -c . || true)"
[ "$sv_sites" -eq 2 ] \
  || reason6 "expected exactly 2 system URL hand-off sites in $(basename "$SUBSCRIPTION_VIEW") (the two policy links), found $sv_sites"
while IFS= read -r s; do
  [ -n "$s" ] || continue
  dest="$(printf '%s\n' "$s" | grep -E "$POLICY_LINK_SHAPE" | grep -oE '"[^"]*://[^"]*"' | tr -d '"' || true)"
  [ -n "$dest" ] && { [ "$dest" = "$POLICY_TERMS" ] || [ "$dest" = "$POLICY_PRIVACY" ]; } \
    || reason6 "a hand-off site in $(basename "$SUBSCRIPTION_VIEW") is not a Link to a pinned policy URL ('Link(\"…\", destination: URL(string: \"$POLICY_TERMS\" or \"$POLICY_PRIVACY\")!)'): $(printf '%s' "$s" | cut -c1-160)"
done <<<"$(grep -nE "$HANDOFF_SYMBOLS" "$SUBSCRIPTION_VIEW" 2>/dev/null || true)"

# Every quoted literal carrying a scheme, comments included, as a sorted
# list (duplicates kept): exactly the pinned pair, once each. A URL the file
# holds but never hands off today is one edit from being handed off.
sv_literals="$(grep -oE '"[^"]*://[^"]*"' "$SUBSCRIPTION_VIEW" 2>/dev/null | tr -d '"' | sort | paste -sd' ' - || true)"
policy_pair="$(printf '%s\n' "$POLICY_TERMS" "$POLICY_PRIVACY" | sort | paste -sd' ' -)"
[ "$sv_literals" = "$policy_pair" ] \
  || reason6 "the quoted URL literals in $(basename "$SUBSCRIPTION_VIEW") are '${sv_literals:-none}', expected exactly the pinned policy URLs '$policy_pair'"

# ProxenosRelay.swift: one ring block, and the pinned texts in its beta arm
# alone. Nothing outside that arm is quoted, comments included.
relay_scan="$(ring_scan "$PROXENOS_RELAY" '"[^"]+"' 2>/dev/null || true)"
relay_directives="$(directives_of "$relay_scan")"
[ "$relay_directives" = "$RING_DIRECTIVES" ] \
  || reason6 "compilation directives in $(basename "$PROXENOS_RELAY") are not exactly '#if $RING_FLAG / #else / #endif' (found: ${relay_directives:-none})"
relay_stray="$(printf '%s\n' "$relay_scan" | grep -E '^[023] ' | head -1 | cut -c3-162 || true)"
[ -z "$relay_stray" ] \
  || reason6 "a quoted text in $(basename "$PROXENOS_RELAY") outside the $RING_FLAG arm: $relay_stray"
relay_beta="$(printf '%s\n' "$relay_scan" | grep '^1 ' | grep -oE '"[^"]+"' | tr -d '"' | paste -sd' ' - || true)"
[ "$relay_beta" = "$RELAY_BETA" ] \
  || reason6 "the $RING_FLAG arm's texts in $(basename "$PROXENOS_RELAY") are '${relay_beta:-none}', expected exactly '$RELAY_BETA'"

if [ -z "$why6" ]; then
  pass "system URL hand-offs are exactly the two pinned policy links, both in $(basename "$SUBSCRIPTION_VIEW"); URL literals only in the holders ($URL_LITERAL_HOLDERS)"
else
  bad "system URL hand-offs are not confined to the two pinned policy URLs"
  printf '%s' "$why6" | while read -r m; do [ -n "$m" ] && note "$m"; done
fi

# --- 7. Apple's age range is asked for from one file ------------------------
# One fixed text, wherever it stands in a line, so an attribute or an access
# level before it changes nothing. As in check 6, a comment that holds it is
# reworded.
AGE_CHECK="$APP_DIR/AgeCheck.swift"
AGE_IMPORT='import DeclaredAgeRange'
age_files=""
while IFS= read -r f; do
  [ -n "$f" ] || continue
  if grep -qF "$AGE_IMPORT" "$f" 2>/dev/null; then age_files="${age_files:+$age_files }$f"; fi
done <<<"$swift_files"
if [ "$age_files" = "$AGE_CHECK" ]; then
  pass "Apple's age range is asked for from $(basename "$AGE_CHECK") alone"
else
  bad "Apple's age range is not asked for from one file"
  note "'$AGE_IMPORT' is in: ${age_files:-no file}; expected $AGE_CHECK alone"
fi

# Informational: the ONE origin each build may reach, echoed so a reviewer
# sees the constants rather than trusting that they are still constants.
printf '\nentitlement origin, production build: %s\n' "${prod_origin:-<none found>}"
printf 'entitlement origin, Beta build:       %s\n' "${beta_origin:-<none found>}"
printf 'StoreKit is the second origin — OS-mediated, no app-level socket.\n'
printf 'handed to the system browser (no app-level socket): %s %s\n' "$POLICY_TERMS" "$POLICY_PRIVACY"

exit "$fail"
