#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The mutation harness for ios/tools/assert-bounded-egress.sh checks 3 to 7
# (release-readiness R1; check 3's approved transitions,
# owed/release-readiness/t9/23; check 6, the policy links' system hand-offs;
# check 7, the one file that asks for the age range).
#
# Check 4 was widened from "exactly one origin literal" to "one literal per
# ring, chosen at compile time", which is the change class behind audit
# finding P23: an assert adjusted until it quietly stopped being able to fire
# (docs/future/0057). The script's PASS lines are quoted in commit bodies as
# evidence, so this harness proves the other direction on every run: each
# injected violation must make the script exit non-zero AND print the target
# check's FAIL line AND the reason note naming that violation. A mutation that
# fails for some other reason proves nothing about the clause it targets.
#
# Each case is a throwaway git repository (the tracked files the checks read,
# taken from the working tree, committed as `main`) in which the FULL script
# runs against `main`, so no check selector or root override exists to be
# abused against the real tree. Check 3 passes trivially there unless a case
# edits a signing file; its cases do, and the approved-transition ones first
# commit the edit on a side branch (the cited commit) and rewrite the fixture
# script's APPROVED_CHANGES. CI's agent-hooks job also runs the script on the
# real tree.
#
# Check 3 judges each signing file by its tree entry (mode and blob) in three
# states: the commit (HEAD), the index and the work tree, and the cited
# commit's entry too (owed/release-readiness/t9/56). M64 and M65 put a symlink
# and a mode change in all three states; M66-M71 put each in ONE state only,
# so every state's arm is proved on its own; M72 cites a commit whose entry
# holds the approved blob as a symlink; M73 stages a gitlink (mode 160000)
# over the regular file, the one case of the not-a-regular-file arm (an
# unmerged index entry, its other form, is read, not pinned). M74 makes a
# LEADING directory of the signing paths a symlink in the work tree alone;
# M75 commits a symlink at a signing path on the base itself, and M76 repairs
# that base on a branch with no approved transition listed; M77 commits a
# retarget of that base's symlink, so all three states hold it, M78 stages
# it alone and M79 makes it in the work tree alone, a change named apart
# from the unrepaired base. Two must-pass
# cases hold the other direction: P10 is M76's repair listed as an approved
# transition, held by its commit; P11 sets core.fileMode=false and makes a
# signing file executable in the work tree alone, a bit git would not
# record. The symlink cases point at ios/tools/ce-approved.bytes (M75, M76
# and P10: ios/tools/rs.bytes, a copy; M77 and M79: ios/tools/rs2.bytes, a
# second copy, while M78 stages the link text alone, a dangling link; M74:
# ios/ProxenosRoot.real, the moved directory), which exist only in the fixture
# repository, never in the real tree.
#
# Then M0, the instrument's own proof: against a copy of the script whose
# check 3 (then 4, 5, 6 and 7) can only PASS, EVERY case targeting that check must
# be reported missed.
#
# Usage: ios/tools/test-assert-bounded-egress.sh [--script PATH [--only LINE]]
#   --script runs the cases against PATH and skips M0 (M0 uses it); --only
#   runs just the cases whose target FAIL line is LINE, without the clean
#   and must-pass cases.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/../.." && pwd)"
SCRIPT="$HERE/assert-bounded-egress.sh"
RUN_M0=true
ONLY=""
usage() { echo "usage: $0 [--script PATH [--only FAIL-LINE]]" >&2; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --script)
      [ -n "${2:-}" ] && [ -f "$2" ] || usage
      SCRIPT="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"; RUN_M0=false; shift 2 ;;
    --only)
      [ -n "${2:-}" ] || usage
      ONLY="$2"; shift 2 ;;
    *) usage ;;
  esac
done
[ -z "$ONLY" ] || [ "$RUN_M0" = false ] || usage

APP="ios/ProxenosRoot/ProxenosRoot"
EC="$APP/EntitlementClient.swift"
SUB="$APP/Subscription.swift"
SK="$APP/Proxenos.storekit"
SV="$APP/SubscriptionView.swift"
PR="$APP/ProxenosRelay.swift"
PBX="ios/ProxenosRoot/ProxenosRoot.xcodeproj/project.pbxproj"
CP="ee/crates/proxenos-entitlementd/compose.yaml"
CB="ee/crates/proxenos-entitlementd/compose.beta.yaml"
# The app target's configurations (its XCConfigurationList entries).
APP_DEBUG_ID="DA3406BA2FF9C329008662BA"
APP_RELEASE_ID="DA3406BB2FF9C329008662BA"
APP_BETA_ID="DA3406E12FF9C329008662BA"
BETA_FLAG_LINE='SWIFT_ACTIVE_COMPILATION_CONDITIONS = "PROXENOS_RING_BETA $(inherited)";' 

FAIL4='FAIL  the entitlement origin is not one immutable constant per ring'
FAIL5='FAIL  the product ids are not pinned per ring'
FAIL3='FAIL  ceremony/signing files changed outside the approved transitions'
FAIL6='FAIL  system URL hand-offs are not confined to the two pinned policy URLs'
PASS6='PASS  system URL hand-offs are exactly the two pinned policy links'
FAIL7="FAIL  Apple's age range is not asked for from one file"
CE="$APP/CeremonyEngine.swift"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/egress-harness.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

# A fresh fixture repository; prints its path. Hooks, signing and the
# caller's identity are kept out of it.
make_fixture() {
  local fx
  fx="$(mktemp -d "$WORK/fx.XXXXXX")"
  ( cd "$REPO_ROOT" && git ls-files -z -- ios/ProxenosRoot "$CP" "$CB" ) |
    while IFS= read -r -d '' f; do
      [ -f "$REPO_ROOT/$f" ] || continue
      mkdir -p "$fx/$(dirname "$f")"
      cp "$REPO_ROOT/$f" "$fx/$f"
    done
  mkdir -p "$fx/ios/tools"
  cp "$SCRIPT" "$fx/ios/tools/assert-bounded-egress.sh"
  git -C "$fx" init -q
  git -C "$fx" symbolic-ref HEAD refs/heads/main
  # Set, not probed: M71 needs git to honour the work tree's bit, and P11
  # sets it false on purpose.
  git -C "$fx" config core.fileMode true
  git -C "$fx" add -A
  git -C "$fx" -c user.name=harness -c user.email=harness@invalid \
    -c commit.gpgsign=false -c core.hooksPath=/dev/null commit -q -m fixture
  printf '%s\n' "$fx"
}

# Rewrite $1 (relative to the fixture, the current directory) through the awk
# program $2 (any further arguments go to awk first: `-v name=text` carries
# text holding quotes or `$(`), and refuse a mutation that failed or changed
# nothing: either would "pass" for the wrong reason. The awk exit is checked
# here because `set -e` does not reach a function called from a `||` list.
edit() {
  local f="$1" prog="$2"
  shift 2
  if ! awk "$@" "$prog" "$f" > "$f.mut"; then
    echo "harness error: the mutation's awk program failed on $f" >&2
    return 1
  fi
  if cmp -s "$f" "$f.mut"; then
    echo "harness error: the mutation did not change $f" >&2
    return 1
  fi
  mv "$f.mut" "$f"
}

m1() { edit "$EC" '{ print } /^[ \t]*let baseURL: URL/ { print "    static let mirrorURL = URL(string: \"https://mirror.proxenos.systems\")!" }'; }
m2() { edit "$EC" '/static let defaultBaseURL = URL\(string: "https:\/\/entitlement\.proxenos\.systems"\)/ { sub(/static let/, "static var") } { print }'; }
m3() { edit "$EC" '/static let defaultBaseURL = URL\(string: "https:\/\/entitlement\.proxenos\.systems"\)/ { held = $0; next } { print } /^#endif/ && held != "" { print held; held = "" }'; }
m4() { edit "$EC" '/^#if PROXENOS_RING_BETA/ { print "#if DEBUG"; print "    static let debugBaseURL = URL(string: \"https://entitlement.dev.proxenos.systems\")!"; print "#endif" } { print }'; }
m5() { edit "$PBX" '{ print } index($0, "'"$APP_RELEASE_ID"' /* Release */ = {") { want = 1 } want && /buildSettings = \{/ { print "\t\t\t\tSWIFT_ACTIVE_COMPILATION_CONDITIONS = PROXENOS_RING_BETA;"; want = 0 }'; }
m6() { edit "$PBX" '{ sub(/PRODUCT_BUNDLE_IDENTIFIER = systems\.proxenos\.Root\.beta;/, "PRODUCT_BUNDLE_IDENTIFIER = systems.proxenos.Root;"); print }'; }
m7() { edit "$EC" '{ gsub(/entitlement\.beta\.proxenos\.systems/, "@BETA@"); gsub(/entitlement\.proxenos\.systems/, "entitlement.beta.proxenos.systems"); gsub(/@BETA@/, "entitlement.proxenos.systems"); print }'; }
m8() { edit "$EC" '{ print } /^[ \t]*let baseURL: URL/ { print "    static let ringName = Bundle.main.object(forInfoDictionaryKey: \"ProxenosRing\") as? String" }'; }
m9() { edit "$SUB" '{ sub(/"systems\.proxenos\.relay\.yearly"/, "\"systems.proxenos.beta.relay.yearly\""); print }'; }
m10() { edit "$CP" '/PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS:/ { sub(/"systems\.proxenos\.relay\.yearly"/, "\"systems.proxenos.relay.monthly,systems.proxenos.relay.yearly\"") } { print }'; }
m11() { [ -f "$CB" ] && rm "$CB"; }
m12() { edit "$PBX" '/SWIFT_ACTIVE_COMPILATION_CONDITIONS = "PROXENOS_RING_BETA \$\(inherited\)";/ { next } { print }'; }
# In the pbxproj, insert the setting $2 first in the configuration block whose
# id is $1.
add_setting() {
  edit "$PBX" '{ print } index($0, id " /* ") && /= \{$/ { want = 1 } want && /buildSettings = \{/ { print "\t\t\t\t" line; want = 0 }' \
    -v id="$1" -v line="$2"
}
# In the pbxproj, replace the Beta configuration's flag line with $1.
swap_beta_flag() {
  edit "$PBX" '{ i = index($0, old); if (i) $0 = substr($0, 1, i - 1) new substr($0, i + length(old)); print }' \
    -v old="$BETA_FLAG_LINE" -v new="$1"
}

m13() { edit "$SK" '{ sub(/"productID" : "systems\.proxenos\.relay\.yearly"/, "\"productID\" : \"systems.proxenos.relay.monthly\""); print }'; }

m14() {
  edit "$EC" '{ sub(/let baseURL: URL = EntitlementClient\.defaultBaseURL/, "let baseURL: URL = RingConfig.origin"); print }'
  printf '%s\n' 'import Foundation' 'enum RingConfig {' \
    '    static let origin = URL(string: UserDefaults.standard.string(forKey: "origin") ?? "")!' '}' > "$APP/RingConfig.swift"
}
m15() { edit "$EC" '{ sub(/let baseURL: URL = EntitlementClient\.defaultBaseURL/, "internal var baseURL: URL = EntitlementClient.defaultBaseURL"); print }'; }
m16() { edit "$EC" '{ sub(/let baseURL: URL = EntitlementClient\.defaultBaseURL/, "let baseURL: URL"); print }'; }
m17() { edit "$EC" '{ print } /^[ \t]*let baseURL: URL/ { print "    static let mirrorURL = URL(string: \"https:\" + \"//mirror.example\")!" }'; }
m18() { edit "$SUB" '{ print } /^[ \t]*var client = EntitlementClient\(\)/ { print "    var ringName = UserDefaults.standard.string(forKey: \"ring\")" }'; }
m19() { swap_beta_flag 'GCC_PREPROCESSOR_DEFINITIONS = "PROXENOS_RING_BETA";'; }
m20() { swap_beta_flag 'SWIFT_ACTIVE_COMPILATION_CONDITIONS = "PROXENOS_RING_BETA_ $(inherited)";'; }
m21() { add_setting "$APP_BETA_ID" '"SWIFT_ACTIVE_COMPILATION_CONDITIONS[sdk=iphoneos*]" = "$(inherited)";'; }
m22() { swap_beta_flag 'SWIFT_ACTIVE_COMPILATION_CONDITIONS = "PROXENOS_RING_$(RING) $(inherited)";'; }
m23() { add_setting "$APP_RELEASE_ID" 'baseConfigurationReference = AAAAAAAAAAAAAAAAAAAAAAAA;'; }
m24() { edit "$PBX" '/^[ \t]*'"$APP_BETA_ID"' \/\* Beta \*\/,$/ { next } { print }'; }
m25() {
  edit "$PBX" 'index($0, id " /* Debug */ = {") { want = 1 } want && /PRODUCT_BUNDLE_IDENTIFIER = / { sub(/systems\.proxenos\.Root;/, "systems.proxenos.Root.beta;"); want = 0 } { print }' \
    -v id="$APP_DEBUG_ID"
}
m26() { edit "$SV" '{ print } /^import / && !done { print "private let betaProduct = \"systems.proxenos.beta.relay.yearly\""; done = 1 }'; }
m80() { edit "$SV" '{ print } /^import / && !done { print "private let bundleID = \"systems.proxenos.Root.beta\""; done = 1 }'; }
m81() { edit "$SV" '{ print } /^import / && !done { print "private let oldService = \"systems.proxenos.ProxenosRoot\""; done = 1 }'; }
m27() { edit "$SUB" '/^#endif/ && !done { print; print "    static var productIDs: [String] { [] }"; done = 1; next } { print }'; }
m28() { edit "$SUB" '/^#endif/ && !done { print; print "    static let legacyID = \"systems.proxenos.relay.monthly\""; done = 1; next } { print }'; }
m29() { edit "$CB" '/PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS:/ { sub(/"systems\.proxenos\.beta\.relay\.yearly"/, "\"systems.proxenos.relay.yearly\"") } { print }'; }
m30() {
  edit "$EC" '{ sub(/URLRequest\(url: baseURL\.appendingPathComponent\(path\)\)/, "URLRequest(url: Mirror.url.appendingPathComponent(path))"); print }'
  printf '%s\n' 'import Foundation' 'enum Mirror {' '    static let url = URL(string: "https://mirror.example")!' '}' > "$APP/Mirror.swift"
}
m31() { edit "$EC" '{ print } /^[ \t]*let baseURL: URL/ { print "    static let mirrorURL = URL.init(string: \"https:\" + \"//mirror.example\")!" }'; }
m32() { edit "$EC" '{ print } /return try await session\.data\(for: request, / { print "            _ = try? await session.data(for: URLRequest(url: baseURL), delegate: RefuseRedirects())" }'; }
m33() { add_setting "$APP_RELEASE_ID" 'RING = BETA;' && add_setting "$APP_RELEASE_ID" 'SWIFT_ACTIVE_COMPILATION_CONDITIONS = "PROXENOS_RING_${RING} $(inherited)";'; }
m34() { add_setting "$APP_RELEASE_ID" 'SWIFT_ACTIVE_COMPILATION_CONDITIONS = (\n\t\t\t\t\t"PROXENOS_RING_$(RING)",\n\t\t\t\t\t"$(inherited)",\n\t\t\t\t);'; }
m35() { edit "$EC" '{ print } /^[ \t]*var request = URLRequest\(/ { print "        request.url = EntitlementClient.defaultBaseURL" }'; }
m36() { edit "$EC" '{ sub(/session\.data\(for: request, delegate: RefuseRedirects\(\)\)/, "session.data(for: request)"); print }'; }
m37() { edit "$EC" '{ sub(/\{ completionHandler\(nil\) \}/, "{ completionHandler(request) }"); print }'; }
# Check 3. ce_approved commits a one-line CeremonyEngine.swift edit on a side
# branch (so `main` stays the base) and lists that exact transition, held by
# that commit, as the fixture script's only approved change; the fields
# default to the honest entry and $1-$3 override from, to and the commit; $4
# overrides the listed path and $5 appends a fifth field.
ce_approved() {
  local from to commit
  # Chained: `set -e` does not reach a function called from a `||` list.
  edit "$CE" '{ print } END { print "// an approved edit" }' \
    && git checkout -q -b approved \
    && git -c user.name=harness -c user.email=harness@invalid -c commit.gpgsign=false \
         -c core.hooksPath=/dev/null commit -q -am "approved edit" \
    && from="${1:-$(git rev-parse "main:$CE")}" \
    && to="${2:-$(git rev-parse "HEAD:$CE")}" \
    && commit="${3:-$(git rev-parse HEAD)}" || return 1
  local path="${4:-$CE}" extra="${5:+ $5}"
  list_approved "$path $from $to $commit$extra"
}
# Make $1 the fixture script's only APPROVED_CHANGES entry.
list_approved() {
  edit ios/tools/assert-bounded-egress.sh '
    /^APPROVED_CHANGES=\($/ { print; print "  \"" entry "\""; skip = 1; next }
    skip && /^\)$/ { skip = 0 }
    !skip { print }' -v entry="$1"
}
fx_commit() {
  git -c user.name=harness -c user.email=harness@invalid -c commit.gpgsign=false \
    -c core.hooksPath=/dev/null commit -q -m "$1"
}
# The tree-entry cases (t9/56). Each starts from ce_approved: the approved
# edit committed and listed, so only the symlink or the mode is wrong.
# link_ce replaces CeremonyEngine.swift in the work tree with a relative
# symlink to a copy of its own (approved) bytes; unlink_ce puts the regular
# file back from that copy.
link_ce() {
  cp "$CE" ios/tools/ce-approved.bytes \
    && rm "$CE" \
    && ln -s ../../tools/ce-approved.bytes "$CE"
}
unlink_ce() { rm "$CE" && cp ios/tools/ce-approved.bytes "$CE"; }
# All three states: committed, so the index and work tree agree with HEAD.
m64() { ce_approved && link_ce && git add "$CE" ios/tools/ce-approved.bytes && fx_commit "a symlink"; }
m65() { ce_approved && chmod +x "$CE" && git update-index --chmod=+x "$CE" && fx_commit "a mode change"; }
# The commit only: committed, then the index and work tree put back.
m66() { m64 && unlink_ce && git add "$CE"; }
m67() { m65 && chmod -x "$CE" && git update-index --chmod=-x "$CE"; }
# The index only: staged, with HEAD and the work tree regular.
m68() { ce_approved && link_ce && git add "$CE" ios/tools/ce-approved.bytes && unlink_ce; }
m69() { ce_approved && git update-index --chmod=+x "$CE"; }
# The work tree only: HEAD and the index regular.
m70() { ce_approved && link_ce; }
m71() { ce_approved && chmod +x "$CE"; }
# The cited commit's entry: it holds the approved blob as a symlink (mode
# 120000, the blob as link text), and HEAD, the index and the work tree hold
# it as the regular file. Written through the index alone, never checked out.
m72() {
  local from to cited
  edit "$CE" '{ print } END { print "// an approved edit" }' \
    && git checkout -q -b approved \
    && from="$(git rev-parse "main:$CE")" \
    && to="$(git hash-object -w "$CE")" \
    && git update-index --cacheinfo "120000,$to,$CE" \
    && fx_commit "the approved blob as a symlink entry" \
    && cited="$(git rev-parse HEAD)" \
    && git update-index --cacheinfo "100644,$to,$CE" \
    && fx_commit "the approved edit as the regular file" || return 1
  list_approved "$CE $from $to $cited"
}
# The index only, as a gitlink: HEAD and the work tree hold the regular
# approved file. git's diff against the base still lists the path and reads
# the work tree's bytes (measured with plain git, t9/56's v2 set).
m73() {
  local head
  ce_approved \
    && head="$(git rev-parse HEAD)" \
    && git update-index --cacheinfo "160000,$head,$CE"
}
# A leading directory as a symlink, in the work tree only: ios/ProxenosRoot
# moves aside and a relative symlink takes its place. Every byte is
# unchanged and HEAD and the index are untouched. The other checks' Swift
# walks start at the app directory, below the link, so they still reach every
# Swift file; check 2's plist count reads git's index, so the link does not
# change it (owed/release-readiness/t9/81).
m74() {
  mv ios/ProxenosRoot ios/ProxenosRoot.real \
    && ln -s ProxenosRoot.real ios/ProxenosRoot
}
# A non-regular entry on the BASE: a symlink at RootSigner.swift, to a copy
# of its own bytes, committed on `main` itself (so HEAD is the base).
m75() {
  cp "$APP/RootSigner.swift" ios/tools/rs.bytes \
    && rm "$APP/RootSigner.swift" \
    && ln -s ../../tools/rs.bytes "$APP/RootSigner.swift" \
    && git add "$APP/RootSigner.swift" ios/tools/rs.bytes \
    && fx_commit "a symlink at a signing path, on the base"
}
# M75's base, repaired on a branch: the regular file put back from its copy
# and committed. M76 lists nothing for it; P10 lists that transition (the
# base's link blob to the regular blob), held by the repair commit.
m76() {
  m75 \
    && git checkout -q -b repair \
    && rm "$APP/RootSigner.swift" \
    && cp ios/tools/rs.bytes "$APP/RootSigner.swift" \
    && git add "$APP/RootSigner.swift" \
    && fx_commit "the signing path repaired"
}
# M75's base symlink retargeted to a second copy of its bytes: committed
# (M77), staged alone (M78), or in the work tree alone (M79). The verdict was
# already FAIL; these pin that the change is named, not folded into the
# unrepaired base.
retarget_rs() {
  cp ios/tools/rs.bytes ios/tools/rs2.bytes \
    && rm "$APP/RootSigner.swift" \
    && ln -s ../../tools/rs2.bytes "$APP/RootSigner.swift"
}
m77() {
  m75 \
    && git checkout -q -b retarget \
    && retarget_rs \
    && git add "$APP/RootSigner.swift" ios/tools/rs2.bytes \
    && fx_commit "the base's symlink retargeted"
}
m78() {
  local blob
  m75 \
    && blob="$(printf '%s' ../../tools/rs2.bytes | git hash-object -w --stdin)" \
    && git update-index --cacheinfo "120000,$blob,$APP/RootSigner.swift"
}
m79() { m75 && retarget_rs; }
p10() {
  local from to commit
  m76 \
    && from="$(git rev-parse "main:$APP/RootSigner.swift")" \
    && to="$(git rev-parse "HEAD:$APP/RootSigner.swift")" \
    && commit="$(git rev-parse HEAD)" || return 1
  list_approved "$APP/RootSigner.swift $from $to $commit"
}
# A checkout git marked core.fileMode=false: the work tree's executable bit
# is one git ignores (`git add` keeps the index's mode), so it changes no
# entry git would record.
p11() { git config core.fileMode false && chmod +x "$CE"; }
m38() { edit "$APP/RootSigner.swift" '{ print } END { print "// an unapproved edit" }'; }
m82() { edit "$APP/SignedFiles.swift" '{ print } END { print "// an unapproved edit" }'; }
m39() { ce_approved && edit "$CE" '{ print } END { print "// one byte past the approval" }'; }
m40() { ce_approved "$(git rev-parse "main:$APP/RootSigner.swift")"; }
m41() { ce_approved "" "" "$(git rev-parse main)"; }
# Committed on a side branch, so the tracked-file count check 1's walk
# compares against drops with it and only check 3 sees the deletion.
m42() {
  git checkout -q -b deleted \
    && git rm -q "$APP/GrantDiff.swift" \
    && git -c user.name=harness -c user.email=harness@invalid -c commit.gpgsign=false \
         -c core.hooksPath=/dev/null commit -q -m "delete a signing file"
}
m43() { ce_approved && edit "$APP/RootSigner.swift" '{ print } END { print "// an unapproved edit" }'; }
m44() { ce_approved "" "" HEAD; }
m45() { ce_approved "" "" "" "" "trailing-token"; }
m46() { ce_approved "" "" "" "$APP/RootSigner.swift"; }
p4() { ce_approved; }
# Check 6. Each hand-off lands in a file that is in no other check's way
# (none is a signing file, none names the client).
m47() { edit "$SV" '{ print } /Link\("Privacy Policy"/ { print "                Link(\"Support\", destination: URL(string: \"https://support.example\")!)" }'; }
m48() { edit "$SV" '{ sub(/proxenos\.systems\/terms\//, "proxenos.systems/tos/"); print }'; }
m49() { edit "$APP/ContentView.swift" '{ print } /^struct ContentView: View \{/ && !done { print "    let help = Link(\"Help\", destination: URL(string: \"https://help.example\")!)"; done = 1 }'; }
# -v processes escapes, so `\\.` arrives as the keypath's `\.`.
m50() {
  edit "$APP/GrantCardView.swift" '{ print } /^struct GrantCardView: View \{/ && !done { print line; done = 1 }' \
    -v line='    @Environment(\\.openURL) private var openURL'
}
m51() { edit "$APP/RingBanner.swift" '{ print } /^import SwiftUI/ && !done { print "private func openHelp() { UIApplication.shared.open(URL(string: \"https://help.example\")!) }"; done = 1 }'; }
m52() { edit "$SV" '{ print } /^import SwiftUI/ && !done { print "private let supportURL = \"https://support.example/help\""; done = 1 }'; }
m53() { edit "$APP/ContentView.swift" '{ print } /^struct ContentView: View \{/ && !done { print "    private let guide = Text(\"Read the [guide](https://guide.example)\")"; done = 1 }'; }
m54() { edit "$APP/ApprovalCopy.swift" '{ print } /^import SwiftUI/ && !done { print "import SafariServices"; done = 1 }'; }
m55() {
  mkdir -p "$APP/Legacy"
  printf '%s\n' 'import SwiftUI' 'struct LegacyLinks: View {' \
    '    var body: some View { Link("Help", destination: URL(string: "https://help.example")!) }' '}' > "$APP/Legacy/SubscriptionView.swift"
}
# Insert the line $2 after the first `import` line of $1 (passed through
# `-v`, so it may hold quotes; it must hold no backslash).
after_import() { edit "$1" '{ print } /^import / && !done { print line; done = 1 }' -v line="$2"; }
# A view whose Link takes a URL variable, so only the hand-off clause can
# name it, in a file called $1: the name carries a character a sed
# substitution would choke on (`|`) or rewrite (`&`).
odd_name_link() {
  printf '%s\n' 'import SwiftUI' 'struct HelpLinks: View {' '    let helpURL: URL' \
    '    var body: some View { Link("Help", destination: helpURL) }' '}' > "$APP/$1"
}
m56() { after_import "$APP/ContentView.swift" 'private let see = Text("see <https://x.example>")'; }
m57() { after_import "$APP/ContentView.swift" 'private let see = Text("see [x](<https://x.example>)")'; }
m58() { after_import "$APP/GrantCardView.swift" 'private let docs = "https://example.com"'; }
m59() { odd_name_link 'Links|Help.swift'; }
m60() { odd_name_link 'Links&Help.swift'; }
m61() { after_import "$APP/RingBanner.swift" 'func go(_ u: URL) { UIApplication.shared.open (u) }'; }
m62() { after_import "$APP/GrantCardView.swift" 'func preview(_ u: URL) -> LPLinkView { LPLinkView(url: u) }'; }
m63() { after_import "$APP/ApprovalCopy.swift" 'func detect(_ t: UITextView) { t.dataDetectorTypes = .all }'; }
# The relay that a build can add. `-v` text holds no backslash.
m85() { edit "$PR" '{ sub(/usw1-1\.relay\.beta/, "usw1-2.relay.beta"); print }'; }
m86() { edit "$PR" '{ sub(/7b430383/, "8b430383"); print }'; }
m87() { edit "$PR" '/static let offered: ProxenosRelay\? = nil/ { print line; next } { print }' -v line='    static let offered: ProxenosRelay? = ProxenosRelay(relay: .init(name: "x", url: "https://relay.example", region: ""), coordinatorIDHex: "")'; }
m88() { after_import "$PR" 'private let mirror = "https://mirror.example"'; }
m89() { edit "$PR" '/^#(if|else|endif)/ { next } /static let offered: ProxenosRelay\? = nil/ { next } { print }'; }
m83() { after_import "$APP/ContentView.swift" '@preconcurrency import DeclaredAgeRange'; }
m84() { edit "$APP/AgeCheck.swift" '!/^import DeclaredAgeRange$/ { print }'; }
# Check 6's other direction: spellings next to a hand-off that are not one.
p5() { after_import "$APP/ContentView.swift" 'private func handle(_ v: some View) -> some View { v.onOpenURL { _ in } }'; }
p6() { after_import "$APP/RingBanner.swift" 'func probe(_ u: URL) -> Bool { UIApplication.shared.canOpenURL(u) }'; }
p7() { after_import "$APP/GrantCardView.swift" 'func call(_ handlers: [(String) -> Void], x: String) { handlers[0](label: x) }'; }
p8() { after_import "$APP/ApprovalCopy.swift" 'let tint = NSColor.linkColor'; }
p9() { after_import "$APP/GrantCardView.swift" 'func wrap<T: View>(_ t: T) -> some View { t }'; }

p1() { edit "$SUB" '{ print } /^[ \t]*var client = EntitlementClient\(\)/ { print "    /// Never read from Bundle.main, UserDefaults or ProcessInfo: the ring is compiled in." }'; }
p2() { edit "$SUB" '{ sub(/var client = EntitlementClient\(\)$/, "var client = EntitlementClient() // not from UserDefaults"); print }'; }
p3() { edit "$SUB" '{ print } /^[ \t]*var client = EntitlementClient\(\)/ { print "    /* getenv and infoDictionary are"; print "       never consulted here */" }'; }

# Edits the checks must PASS: id | edit | description [| a line that must print]
PASS_CASES=(
  "P1|p1|a doc comment naming Bundle.main, UserDefaults and ProcessInfo in Subscription.swift"
  "P2|p2|a trailing comment naming UserDefaults"
  "P3|p3|a block comment naming getenv and infoDictionary"
  "P4|p4|a CeremonyEngine.swift edit listed as an approved transition, held by its commit|PASS  approved signing-file transition: $CE "
  "P5|p5|.onOpenURL (inbound) in ContentView.swift|$PASS6"
  "P6|p6|UIApplication.shared.canOpenURL (a probe) in RingBanner.swift|$PASS6"
  "P7|p7|an argument label after a subscript, handlers[0](label: x)|$PASS6"
  "P8|p8|a .linkColor identifier|$PASS6"
  "P9|p9|a generic constraint, <T: View>|$PASS6"
  "P10|p10|a non-regular base entry repaired, the repair listed as an approved transition, held by its commit|PASS  approved signing-file transition: $APP/RootSigner.swift "
  "P11|p11|core.fileMode=false, a signing file made executable in the work tree alone|ceremony/signing files are byte-unchanged vs main ("
)

# id | mutation | target FAIL line | reason note (a substring) | description
CASES=(
  "M1|m1|$FAIL4|quoted URL literals|a third origin literal"
  "M2|m2|$FAIL4|is not of the shape|static var"
  "M3|m3|$FAIL4|outside the ring block|a declaration outside the #if"
  "M4|m4|$FAIL4|compilation directives in EntitlementClient.swift|an #if DEBUG arm with another origin"
  "M5|m5|$FAIL4|appears outside the app target's Beta configuration|the flag on Release"
  "M6|m6|$FAIL4|the Beta configuration's bundle id|Beta carrying the production bundle id"
  "M7|m7|$FAIL4|arm's origin is 'https://entitlement.proxenos.systems'|the arms swapped"
  "M8|m8|$FAIL4|a runtime configuration source|a Bundle.main read"
  "M9|m9|$FAIL5|the #else arm's product ids|a beta product id in #else"
  "M10|m10|$FAIL5|compose.yaml's product ids|compose.yaml re-adding the retired monthly id"
  "M11|m11|$FAIL5|compose.beta.yaml's product ids are '<absent>'|compose.beta.yaml absent"
  "M12|m12|$FAIL4|does not set PROXENOS_RING_BETA|the Beta configuration without the flag"
  "M13|m13|$FAIL5|Proxenos.storekit's product ids|Proxenos.storekit carrying a monthly id"
  "M14|m14|$FAIL4|baseURL is not exactly|baseURL from a runtime-config type in another file"
  "M15|m15|$FAIL4|baseURL is not exactly|internal var baseURL"
  "M16|m16|$FAIL4|baseURL is not exactly|baseURL with no default (a caller sets it)"
  "M17|m17|$FAIL4|URL construction outside|an origin split across two literals"
  "M18|m18|$FAIL4|runtime configuration source in a file that names|a UserDefaults read in Subscription.swift"
  "M19|m19|$FAIL4|does not set PROXENOS_RING_BETA|the bare flag token under GCC_PREPROCESSOR_DEFINITIONS"
  "M20|m20|$FAIL4|does not set PROXENOS_RING_BETA|a misspelt flag token"
  "M21|m21|$FAIL4|conditional SWIFT_ACTIVE_COMPILATION_CONDITIONS|a device-only override dropping the flag"
  "M22|m22|$FAIL4|build-setting reference|the flag spelt through \$(RING)"
  "M23|m23|$FAIL4|baseConfigurationReference|an xcconfig layered under Release"
  "M24|m24|$FAIL4|were not all found|Beta dropped from the app's configuration list"
  "M25|m25|$FAIL4|configuration $APP_DEBUG_ID's bundle id|Debug carrying the beta bundle id"
  "M26|m26|$FAIL5|outside Subscription.swift|a beta product id in SubscriptionView.swift"
  "M80|m80|$FAIL5|outside Subscription.swift|the beta bundle id, which only extends the keychain name, in SubscriptionView.swift"
  "M81|m81|$FAIL5|outside Subscription.swift|the retired keychain name, in SubscriptionView.swift"
  "M27|m27|$FAIL5|one 'static let productIDs = [' per arm|a second productIDs declaration"
  "M28|m28|$FAIL5|product id literal outside the ring block|a product id outside the ring block"
  "M29|m29|$FAIL5|compose.beta.yaml's product ids|compose.beta.yaml carrying the production id"
  "M30|m30|$FAIL4|the request is not built exactly once|the request sent to a third origin from another file"
  "M31|m31|$FAIL4|URL construction outside|an origin split across literals through URL.init"
  "M32|m32|$FAIL4|the session is not used exactly|a second session call"
  "M33|m33|$FAIL4|\${RING}|the flag spelt through \${RING} on Release"
  "M34|m34|$FAIL4|\"PROXENOS_RING_\$(RING)\",|the flag spelt on an array continuation line"
  "M35|m35|$FAIL4|URL construction outside|the request's url reassigned"
  "M36|m36|$FAIL4|the session is not used exactly as pinned|the call without RefuseRedirects (d41407e0's send)"
  "M37|m37|$FAIL4|the session is not used exactly as pinned|a delegate that follows the redirect"
  "M38|m38|$FAIL3|RootSigner.swift|an unlisted signing-file edit"
  "M82|m82|$FAIL3|SignedFiles.swift|an unlisted edit to the file whose signers() a signing asks"
  "M39|m39|$FAIL3|CeremonyEngine.swift|a byte past an approved transition"
  "M40|m40|$FAIL3|CeremonyEngine.swift|an approved transition listed from another base blob"
  "M41|m41|$FAIL3|CeremonyEngine.swift|an approved transition cited to a commit that lacks its blob"
  "M42|m42|$FAIL3|GrantDiff.swift|a deleted signing file"
  "M43|m43|$FAIL3|RootSigner.swift|an approved transition beside an unlisted edit"
  "M44|m44|$FAIL3|CeremonyEngine.swift|an approved transition cited by a ref, not a commit id"
  "M45|m45|$FAIL3|CeremonyEngine.swift|an approved transition with a fifth field"
  "M46|m46|$FAIL3|CeremonyEngine.swift|an approved transition listed under another signing file's path"
  "M64|m64|$FAIL3|CeremonyEngine.swift: a symlink (mode 120000) in the commit (HEAD)|an approved transition committed as a symlink to its bytes"
  "M65|m65|$FAIL3|CeremonyEngine.swift: mode 100644 -> 100755 in the commit (HEAD)|an approved transition committed with the executable bit"
  "M66|m66|$FAIL3|CeremonyEngine.swift: a symlink (mode 120000) in the commit (HEAD)|a committed symlink, the index and work tree put back"
  "M67|m67|$FAIL3|CeremonyEngine.swift: mode 100644 -> 100755 in the commit (HEAD)|a committed mode change, the index and work tree put back"
  "M68|m68|$FAIL3|CeremonyEngine.swift: a symlink (mode 120000) in the index|a staged symlink, the work tree regular"
  "M69|m69|$FAIL3|CeremonyEngine.swift: mode 100644 -> 100755 in the index|a staged mode change, the work tree regular"
  "M70|m70|$FAIL3|CeremonyEngine.swift: a symlink (mode 120000) in the work tree|a symlink in the work tree only"
  "M71|m71|$FAIL3|CeremonyEngine.swift: mode 100644 -> 100755 in the work tree|a mode change in the work tree only"
  "M72|m72|$FAIL3|whose entry is mode 120000, not 100644|an approved transition cited to a commit holding its blob as a symlink"
  "M73|m73|$FAIL3|CeremonyEngine.swift: not a regular file in the index (160000)|a gitlink staged over the regular file"
  "M74|m74|$FAIL3|CeremonyEngine.swift: its directory ios/ProxenosRoot is a symlink in the work tree|a leading directory of the signing paths symlinked in the work tree"
  "M75|m75|$FAIL3|RootSigner.swift: not a regular file at the base (120000)|a symlink at a signing path committed on the base"
  "M76|m76|$FAIL3|not an approved transition|a non-regular base entry repaired with no approved transition listed"
  "M77|m77|$FAIL3|RootSigner.swift: the base's non-regular entry (120000) changed in the commit (HEAD)|the base's symlink retargeted and committed"
  "M78|m78|$FAIL3|RootSigner.swift: the base's non-regular entry (120000) changed in the index|the base's symlink retargeted in the index alone"
  "M79|m79|$FAIL3|RootSigner.swift: the base's non-regular entry (120000) changed in the work tree|the base's symlink retargeted in the work tree alone"
  "M47|m47|$FAIL6|hand-off sites in SubscriptionView.swift (the two policy links), found 3|a third Link in SubscriptionView.swift"
  "M48|m48|$FAIL6|is not a Link to a pinned policy URL|a policy link moved from /terms/ to /tos/"
  "M49|m49|$FAIL6|outside SubscriptionView.swift: ContentView.swift:|a Link in ContentView.swift"
  "M50|m50|$FAIL6|outside SubscriptionView.swift: GrantCardView.swift:|the openURL environment action in GrantCardView.swift"
  "M51|m51|$FAIL6|outside SubscriptionView.swift: RingBanner.swift:|UIApplication.shared.open in RingBanner.swift"
  "M52|m52|$FAIL6|the quoted URL literals in SubscriptionView.swift are|a URL literal in SubscriptionView.swift that no Link carries"
  "M53|m53|$FAIL6|[guide](https://guide.example)|a Markdown link inside a Text in ContentView.swift"
  "M54|m54|$FAIL6|outside SubscriptionView.swift: ApprovalCopy.swift:|import SafariServices in ApprovalCopy.swift"
  "M55|m55|$FAIL6|outside SubscriptionView.swift: Legacy/SubscriptionView.swift:|a Link in a second SubscriptionView.swift, in a subdirectory"
  "M56|m56|$FAIL6|hand-off outside SubscriptionView.swift: ContentView.swift:|a Markdown autolink <https://…> in a Text in ContentView.swift"
  "M57|m57|$FAIL6|hand-off outside SubscriptionView.swift: ContentView.swift:|a Markdown link to an autolink, [x](<https://…>), in ContentView.swift"
  "M58|m58|$FAIL6|outside the allow-listed URL holders: GrantCardView.swift:|a bare https literal in GrantCardView.swift"
  "M59|m59|$FAIL6|hand-off outside SubscriptionView.swift: Links|a Link in a file whose name holds a pipe"
  "M60|m60|$FAIL6|hand-off outside SubscriptionView.swift: Links&Help.swift:|a Link in a file whose name holds an ampersand"
  "M61|m61|$FAIL6|hand-off outside SubscriptionView.swift: RingBanner.swift:|.open (u), whitespace before the paren, in RingBanner.swift"
  "M62|m62|$FAIL6|hand-off outside SubscriptionView.swift: GrantCardView.swift:|LPLinkView(url: u) in GrantCardView.swift"
  "M63|m63|$FAIL6|hand-off outside SubscriptionView.swift: ApprovalCopy.swift:|dataDetectorTypes = .all in ApprovalCopy.swift"
  "M85|m85|$FAIL6|arm's texts in ProxenosRelay.swift are|another relay's address"
  "M86|m86|$FAIL6|arm's texts in ProxenosRelay.swift are|another coordinator's id"
  "M87|m87|$FAIL6|a quoted text in ProxenosRelay.swift outside the PROXENOS_RING_BETA arm|a relay in the production build"
  "M88|m88|$FAIL6|a quoted text in ProxenosRelay.swift outside the PROXENOS_RING_BETA arm|a second address beside the ring block"
  "M89|m89|$FAIL6|compilation directives in ProxenosRelay.swift|the beta relay in every build"
  "M83|m83|$FAIL7|$APP/ContentView.swift|a second file that asks for the age range"
  "M84|m84|$FAIL7|is in: no file; expected|no file that asks for the age range"
)

misses=0
run_script() {
  local rc=0
  out="$(cd "$1" && bash ios/tools/assert-bounded-egress.sh main 2>&1)" || rc=$?
  return "$rc"
}

if [ -z "$ONLY" ]; then
fx="$(make_fixture)"
rc=0; run_script "$fx" || rc=$?
if [ "$rc" -eq 0 ] && ! printf '%s\n' "$out" | grep -q '^FAIL' \
  && printf '%s\n' "$out" | grep -q '^PASS  the entitlement origin is one immutable constant per ring' \
  && printf '%s\n' "$out" | grep -q '^PASS  the product ids are pinned per ring' \
  && printf '%s\n' "$out" | grep -qF "$PASS6"; then
  echo "ok    clean tree: exit 0, every check PASS"
else
  echo "MISS  clean tree: exit $rc"
  printf '%s\n' "$out" | sed 's/^/        /'
  misses=$((misses + 1))
fi

# Must-PASS cases: edits the checks must NOT fire on (the other direction of
# a clause that strips something, so stripping too much is caught too).
for c in "${PASS_CASES[@]}"; do
  IFS='|' read -r id fn desc must <<<"$c"
  fx="$(make_fixture)"
  ( cd "$fx" && "$fn" ) || { echo "MISS  $id ($desc): harness error applying the edit"; misses=$((misses + 1)); continue; }
  rc=0; run_script "$fx" || rc=$?
  if [ "$rc" -eq 0 ] && ! printf '%s\n' "$out" | grep -q '^FAIL' \
    && { [ -z "$must" ] || printf '%s\n' "$out" | grep -qF "$must"; }; then
    echo "ok    $id $desc: exit 0, every check PASS"
  else
    echo "MISS  $id $desc: exit $rc; expected exit 0 and no FAIL"
    printf '%s\n' "$out" | grep -E '^(FAIL|  )' | sed 's/^/        /'
    misses=$((misses + 1))
  fi
done
fi

for c in "${CASES[@]}"; do
  IFS='|' read -r id fn want reason desc <<<"$c"
  [ -z "$ONLY" ] || [ "$want" = "$ONLY" ] || continue
  fx="$(make_fixture)"
  ( cd "$fx" && "$fn" ) || { echo "MISS  $id ($desc): harness error applying the mutation"; misses=$((misses + 1)); continue; }
  rc=0; run_script "$fx" || rc=$?
  if [ "$rc" -ne 0 ] && printf '%s\n' "$out" | grep -qxF "$want" \
    && printf '%s\n' "$out" | grep -qF "$reason"; then
    echo "ok    $id $desc: exit $rc, '$want' + '$reason'"
  else
    echo "MISS  $id $desc: exit $rc; expected non-zero, '$want' and '$reason'"
    printf '%s\n' "$out" | grep -E '^(FAIL|  )' | sed 's/^/        /'
    misses=$((misses + 1))
  fi
done

if [ "$RUN_M0" = true ]; then
  # M0: a check that can only PASS must make EVERY case targeting it fail,
  # once for each check; only those cases run (--only), since no other case
  # can change. The neutering is an exact-text edit of that check's one FAIL
  # call, and it must hit exactly once.
  for m0 in "3|ceremony/signing files changed outside the approved transitions" \
            "4|the entitlement origin is not one immutable constant per ring" \
            "5|the product ids are not pinned per ring" \
            "6|system URL hand-offs are not confined to the two pinned policy URLs" \
            "7|Apple's age range is not asked for from one file"; do
    IFS='|' read -r check text <<<"$m0"
    neutered="$WORK/neutered-$check.sh"
    if ! awk -v from="bad \"$text\"" -v to="pass \"$text\"" '
        { i = index($0, from); if (i) { $0 = substr($0, 1, i - 1) to substr($0, i + length(from)); n++ } print }
        END { exit (n == 1 ? 0 : 1) }' "$SCRIPT" > "$neutered"; then
      echo "MISS  M0 check $check: could not neuter its FAIL call (moved or duplicated?)"
      misses=$((misses + 1))
      continue
    fi
    targeted=0
    for c in "${CASES[@]}"; do
      IFS='|' read -r _ _ want _ _ <<<"$c"
      [ "$want" = "FAIL  $text" ] && targeted=$((targeted + 1))
    done
    m0rc=0; m0out="$(bash "$0" --script "$neutered" --only "FAIL  $text" 2>&1)" || m0rc=$?
    m0miss="$(printf '%s\n' "$m0out" | grep -c '^MISS' || true)"
    m0ok="$(printf '%s\n' "$m0out" | grep -c '^ok' || true)"
    if [ "$m0rc" -ne 0 ] && [ "$targeted" -gt 0 ] && [ "$m0miss" -eq "$targeted" ] && [ "$m0ok" -eq 0 ]; then
      echo "ok    M0 the harness against a neutered check $check: exit $m0rc, all $targeted targeted case(s) reported MISS"
    else
      echo "MISS  M0 the harness against a neutered check $check exited $m0rc: $m0miss of $targeted targeted case(s) MISS, $m0ok ok; the instrument does not fire for every case"
      misses=$((misses + 1))
    fi
  done
fi

if [ "$misses" -eq 0 ]; then
  echo "PASS  assert-bounded-egress.sh checks 3-7: clean tree passes, every mutation is caught for its own reason"
  exit 0
fi
echo "FAIL  $misses harness case(s) missed"
exit 1
