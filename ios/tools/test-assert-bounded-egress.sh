#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The mutation harness for ios/tools/assert-bounded-egress.sh checks 4 and 5
# (release-readiness R1).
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
# runs against `main`. Check 3 then passes trivially, so no check selector or
# root override exists to be abused against the real tree; the cost is that
# this harness says nothing about check 3, which the real-tree run in each
# commit body covers.
#
# Then M0, the instrument's own proof: the same cases run against a copy of the
# script whose check 4 (then check 5) can only PASS, and each run must fail.
#
# Usage: ios/tools/test-assert-bounded-egress.sh [--script PATH]
#   --script runs the cases against PATH and skips M0 (M0 uses it).

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/../.." && pwd)"
SCRIPT="$HERE/assert-bounded-egress.sh"
RUN_M0=true
case "${1:-}" in
  --script) SCRIPT="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"; RUN_M0=false ;;
  "") ;;
  *) echo "usage: $0 [--script PATH]" >&2; exit 2 ;;
esac

APP="ios/ProxenosRoot/ProxenosRoot"
EC="$APP/EntitlementClient.swift"
SUB="$APP/Subscription.swift"
SK="$APP/Proxenos.storekit"
PBX="ios/ProxenosRoot/ProxenosRoot.xcodeproj/project.pbxproj"
CP="ee/crates/proxenos-entitlementd/compose.yaml"
CB="ee/crates/proxenos-entitlementd/compose.beta.yaml"
# The app target's Release configuration (its XCConfigurationList entry).
APP_RELEASE_ID="DA3406BB2FF9C329008662BA"

FAIL4='FAIL  the entitlement origin is not one immutable constant per ring'
FAIL5='FAIL  the product ids are not pinned per ring'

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
  git -C "$fx" add -A
  git -C "$fx" -c user.name=harness -c user.email=harness@invalid \
    -c commit.gpgsign=false -c core.hooksPath=/dev/null commit -q -m fixture
  printf '%s\n' "$fx"
}

# Rewrite $1 (relative to the fixture, the current directory) through the awk
# program $2, and refuse a mutation that changed nothing: a no-op edit would
# "pass" for the wrong reason.
edit() {
  local f="$1" prog="$2"
  awk "$prog" "$f" > "$f.mut"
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
m6() { edit "$PBX" '{ sub(/PRODUCT_BUNDLE_IDENTIFIER = systems\.proxenos\.ProxenosRoot\.beta;/, "PRODUCT_BUNDLE_IDENTIFIER = systems.proxenos.ProxenosRoot;"); print }'; }
m7() { edit "$EC" '{ gsub(/entitlement\.beta\.proxenos\.systems/, "@BETA@"); gsub(/entitlement\.proxenos\.systems/, "entitlement.beta.proxenos.systems"); gsub(/@BETA@/, "entitlement.proxenos.systems"); print }'; }
m8() { edit "$EC" '{ print } /^[ \t]*let baseURL: URL/ { print "    static let ringName = Bundle.main.object(forInfoDictionaryKey: \"ProxenosRing\") as? String" }'; }
m9() { edit "$SUB" '{ sub(/"systems\.proxenos\.relay\.yearly"/, "\"systems.proxenos.beta.relay.yearly\""); print }'; }
m10() { edit "$CP" '/PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS:/ { sub(/"systems\.proxenos\.relay\.yearly"/, "\"systems.proxenos.relay.monthly,systems.proxenos.relay.yearly\"") } { print }'; }
m11() { [ -f "$CB" ] && rm "$CB"; }
m12() { edit "$PBX" '/SWIFT_ACTIVE_COMPILATION_CONDITIONS = "PROXENOS_RING_BETA \$\(inherited\)";/ { next } { print }'; }
m13() { edit "$SK" '{ sub(/"productID" : "systems\.proxenos\.relay\.yearly"/, "\"productID\" : \"systems.proxenos.relay.monthly\""); print }'; }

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
)

misses=0
run_script() {
  local rc=0
  out="$(cd "$1" && bash ios/tools/assert-bounded-egress.sh main 2>&1)" || rc=$?
  return "$rc"
}

fx="$(make_fixture)"
rc=0; run_script "$fx" || rc=$?
if [ "$rc" -eq 0 ] && ! printf '%s\n' "$out" | grep -q '^FAIL' \
  && printf '%s\n' "$out" | grep -q '^PASS  the entitlement origin is one immutable constant per ring' \
  && printf '%s\n' "$out" | grep -q '^PASS  the product ids are pinned per ring'; then
  echo "ok    clean tree: exit 0, every check PASS"
else
  echo "MISS  clean tree: exit $rc"
  printf '%s\n' "$out" | sed 's/^/        /'
  misses=$((misses + 1))
fi

for c in "${CASES[@]}"; do
  IFS='|' read -r id fn want reason desc <<<"$c"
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
  # M0: a check that can only PASS must make the cases above fail, once for
  # each check. The neutering is an exact-text edit of that check's one FAIL
  # call, and it must hit exactly once.
  for m0 in "4|the entitlement origin is not one immutable constant per ring" \
            "5|the product ids are not pinned per ring"; do
    IFS='|' read -r check text <<<"$m0"
    neutered="$WORK/neutered-$check.sh"
    if ! awk -v from="bad \"$text\"" -v to="pass \"$text\"" '
        { i = index($0, from); if (i) { $0 = substr($0, 1, i - 1) to substr($0, i + length(from)); n++ } print }
        END { exit (n == 1 ? 0 : 1) }' "$SCRIPT" > "$neutered"; then
      echo "MISS  M0 check $check: could not neuter its FAIL call (moved or duplicated?)"
      misses=$((misses + 1))
      continue
    fi
    m0rc=0; m0out="$(bash "$0" --script "$neutered" 2>&1)" || m0rc=$?
    m0miss="$(printf '%s\n' "$m0out" | grep -c '^MISS' || true)"
    if [ "$m0rc" -ne 0 ] && [ "$m0miss" -gt 0 ]; then
      echo "ok    M0 the harness against a neutered check $check: exit $m0rc, $m0miss case(s) reported MISS"
    else
      echo "MISS  M0 the harness against a neutered check $check exited $m0rc with $m0miss MISS line(s); the instrument does not fire"
      misses=$((misses + 1))
    fi
  done
fi

if [ "$misses" -eq 0 ]; then
  echo "PASS  assert-bounded-egress.sh checks 4-5: clean tree passes, every mutation is caught for its own reason"
  exit 0
fi
echo "FAIL  $misses harness case(s) missed"
exit 1
