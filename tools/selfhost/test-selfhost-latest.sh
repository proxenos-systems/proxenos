#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for selfhost's `--from latest` resolution and the guards around
# it, with a PATH-shimmed `gh` (and zstd). selfhost is SOURCED (it stops before
# its dispatch when not executed), so the table drives resolve_latest_run,
# refuse_downgrade and prepare_artifact directly.
#
# The fake `gh` answers only the calls the code under test makes and fails
# loudly (exit 99) on anything else. It serves a STALE `gh run list` (a 09-28
# run id) to anything that asks, so a resolver that goes back to the listing
# picks the stale id, and every resolver row also asserts the listing was never
# called. Each call is appended to $FAKE/calls. Registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
SELFHOST="${SELFHOST_UNDER_TEST:-$here/selfhost}"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/selfhost-latest-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"

STALE_RUN=99999999

cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
echo "gh $*" >>"$FAKE/calls"
R=repos/test/repo
case "$*" in
  "api $R/commits/main --jq .sha")
    [ -e "$FAKE/headfail" ] && exit 1
    cat "$FAKE/head" ;;
  "api $R/commits?sha=main&per_page=100 --jq .[].sha") cat "$FAKE/list" ;;
  "api $R/actions/runs?head_sha="*)
    sha="${2#"$R"/actions/runs?head_sha=}"; sha="${sha%%&*}"
    [ -e "$FAKE/err.$sha" ] && exit 1
    # The unfiltered query also sees pull_request runs; the push+main one does not.
    case "$*" in
      *"event=push&branch=main"*) f="$FAKE/runs.$sha" ;;
      *) f="$FAKE/prruns.$sha"; [ -e "$f" ] || f="$FAKE/runs.$sha" ;;
    esac
    [ -e "$f" ] && cat "$f"
    exit 0 ;;
  "api $R/actions/runs/"*"/jobs"*)
    id="${2#"$R"/actions/runs/}"; id="${id%%/*}"
    case "$*" in *proxd-artifact-macos*) os=macos ;; *proxd-artifact-linux*) os=linux ;; *) exit 99 ;; esac
    [ -e "$FAKE/jobs.$id.$os" ] && cat "$FAKE/jobs.$id.$os"
    exit 0 ;;
  "api $R/compare/"*)
    [ -e "$FAKE/comparefail" ] && exit 1
    cat "$FAKE/compare" ;;
  "attestation verify "*)
    [ -e "$FAKE/attfail" ] && exit 1
    exit 0 ;;
  # The stale listing the old resolver trusted.
  "run list "*) echo "$STALE_RUN" ;;
  "run view "*) echo success ;;
  *) echo "fake gh: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
# zstd -dc <file>: the test bundle is a plain tar, so decompression is `cat`.
cat >"$tmp/bin/zstd" <<'EOF'
#!/usr/bin/env bash
echo "zstd $*" >>"$FAKE/calls"
cat "$2"
EOF
chmod +x "$tmp/bin/gh" "$tmp/bin/zstd"
export STALE_RUN

fails=0
scenario() { rm -rf "${tmp:?}/$1"; mkdir -p "$tmp/$1"; }
put() { printf '%s\n' "$3" >"$tmp/$1/$2"; }
T=$'\t'
# A push run for a commit: id, status, conclusion; and its per-platform job.
run() { put "$1" "runs.$2" "$3${T}$4${T}$5"; }
job() { put "$1" "jobs.$2.$3" "$4"; }

# drive <scenario> <bash snippet>: run the snippet with selfhost sourced and the
# fake gh first on PATH. Sets OUT (stdout+stderr) and STATUS.
drive() {
  local fake="$tmp/$1"
  : >"$fake/calls"
  OUT="$(PATH="$tmp/bin:$PATH" FAKE="$fake" SELFHOST_GH_REPO=test/repo \
    SELFHOST_HOME="$fake/home" bash -c 'source "$1"; shift; eval "$1"' _ "$SELFHOST" "$2" 2>&1)"
  STATUS=$?
}
verdict() { # <name> <ok|msg>
  if [ "$2" = ok ]; then printf 'PASS  %s\n' "$1"
  else
    printf 'FAIL  %s (%s)\n' "$1" "$2"; fails=$((fails + 1))
    while IFS= read -r l; do printf '    | %s\n' "$l"; done <<<"$OUT"
  fi
}
# resolve <name> <os> <want exit> <want run id|-> <needle|-> : one resolver row.
resolve() {
  local name="$1" os="$2" want_exit="$3" want_run="$4" needle="$5" why=ok
  drive "$name" "${6:-:}; resolve_latest_run $os; echo \"RESOLVED=\$LATEST_RUN_ID/\$LATEST_RUN_SHA\""
  if [ "$STATUS" -ne "$want_exit" ]; then why="exit $STATUS, expected $want_exit"
  elif [ "$want_run" != - ] && ! grep -Fq "RESOLVED=$want_run" <<<"$OUT"; then why="did not resolve $want_run"
  elif [ "$needle" != - ] && ! grep -Fq -- "$needle" <<<"$OUT"; then why="missing: $needle"
  elif grep -q '^gh run list' "$tmp/$name/calls"; then why="called the run listing"
  fi
  verdict "$name/$os" "$why"
}

# 1. The 10-02 incident: the listing is stale, the commits say HEAD is green.
scenario stale-listing
put stale-listing head head1; put stale-listing list $'head1\nold1'
run stale-listing head1 1001 completed success; job stale-listing 1001 macos success
run stale-listing old1 55 completed success; job stale-listing 55 macos success
resolve stale-listing macos 0 1001/head1 'resolved main HEAD'

# 2. HEAD still building: walk to the newest green, and say so.
scenario head-building
put head-building head head1; put head-building list $'head1\nprev1\nold1'
run head-building head1 2001 in_progress ""; job head-building 2001 macos ""
run head-building prev1 2002 completed success; job head-building 2002 macos success
run head-building old1 2003 completed success; job head-building 2003 macos success
resolve head-building macos 0 2002/prev1 'is in_progress'

# 3. HEAD failed.
scenario head-failed
put head-failed head head1; put head-failed list $'head1\nprev1'
run head-failed head1 3001 completed failure; job head-failed 3001 macos failure
run head-failed prev1 3002 completed success; job head-failed 3002 macos success
resolve head-failed macos 0 3002/prev1 'proxd-artifact-macos failure'

# 4. Only the OTHER platform's producer is green on HEAD: exact-name contract.
scenario other-platform
put other-platform head head1; put other-platform list $'head1\nprev1'
run other-platform head1 4001 completed failure
job other-platform 4001 linux success; job other-platform 4001 macos failure
run other-platform prev1 4002 completed success; job other-platform 4002 macos success
resolve other-platform macos 0 4002/prev1 'passed over 1'
# ... and the same commit serves linux.
resolve other-platform linux 0 4001/head1 'resolved main HEAD'

# 5. A PR-branch commit carries a green pull_request run of the same workflow;
#    only the push-on-main query may be asked, so it must not be picked.
scenario pr-noise
put pr-noise head head1; put pr-noise list $'head1\nbranch1\nprev1'
run pr-noise head1 5001 completed failure; job pr-noise 5001 macos failure
put pr-noise "prruns.branch1" "5002${T}completed${T}success"; job pr-noise 5002 macos success
run pr-noise prev1 5003 completed success; job pr-noise 5003 macos success
resolve pr-noise macos 0 5003/prev1 -

# 6. HEAD has no push run registered yet.
scenario head-unregistered
put head-unregistered head head1; put head-unregistered list $'head1\nprev1'
run head-unregistered prev1 6001 completed success; job head-unregistered 6001 macos success
resolve head-unregistered macos 0 6001/prev1 'no push run registered yet'

# 7. Nothing green inside the walk limit.
scenario none-green
put none-green head head1; put none-green list $'head1\nprev1\nold1'
run none-green head1 7001 completed failure; job none-green 7001 macos failure
resolve none-green macos 1 - 'expire after 14 days' 'LATEST_WALK_MAX=2'

# 8. main's HEAD unreadable: fatal, and not a fallback to the listing.
scenario head-unreadable
put head-unreadable head head1; put head-unreadable list head1; : >"$tmp/head-unreadable/headfail"
resolve head-unreadable macos 1 - "cannot read main's HEAD"

# 9. A probe that ERRORS is not "no run": picking an older build in silence is
#    the bug. HEAD's probe fails while an older commit is green.
scenario probe-error
put probe-error head head1; put probe-error list $'head1\nprev1'
: >"$tmp/probe-error/err.head1"
run probe-error prev1 9001 completed success; job probe-error 9001 macos success
resolve probe-error macos 1 - 'cannot read the CI runs for main commit head1'

# --- prepare_artifact and refuse_downgrade ------------------------------------

# A bundle for this host, as a plain tar the zstd shim passes through.
# shellcheck disable=SC2016 # the snippet is eval'd inside the sourced shell
BUNDLE='mk() {
  local d="$FAKE/pl/proxd-bundle" os arch
  read -r os arch <<<"$(host_os_arch)"
  rm -rf "$FAKE/pl"; mkdir -p "$d"
  printf "{\n  \"os\": \"%s\",\n  \"arch\": \"%s\",\n  \"git_sha\": \"%s\",\n  \"git_sha_full\": \"%s\",\n  \"signed\": \"true\"\n}\n" "$os" "$arch" "${1:0:7}" "$1" >"$d/manifest.json"
  echo x >"$d/proxd"
  ( cd "$d" && if command -v sha256sum >/dev/null 2>&1; then sha256sum proxd manifest.json; else shasum -a 256 proxd manifest.json; fi >SHA256SUMS )
  tar -cf "$FAKE/bundle.tar" -C "$FAKE/pl" proxd-bundle
}'

# prepare <name> <want exit> <needle|-> <setup>: prepare_artifact on a bundle of
# $HEADSHA with the running build and compare answer from the scenario.
prepare() {
  local name="$1" want_exit="$2" needle="$3" why=ok
  drive "$name" "$BUNDLE
    mkdir -p \"\$SELFHOST_HOME/bin\"
    ln -sfn proxd-$4 \"\$SELFHOST_HOME/bin/current\"
    mk $5
    $6
    prepare_artifact \"\$FAKE/bundle.tar\"; echo PREPARED"
  if [ "$STATUS" -ne "$want_exit" ]; then why="exit $STATUS, expected $want_exit"
  elif [ "$needle" != - ] && ! grep -Fq -- "$needle" <<<"$OUT"; then why="missing: $needle"
  fi
  verdict "$name" "$why"
}
SHA_A=aaaaaaa1111111111111111111111111111111aa
SHA_B=bbbbbbb2222222222222222222222222222222bb

# 10. The attested bytes must be the commit the resolver chose.
scenario bind-mismatch; put bind-mismatch compare ahead
prepare bind-mismatch 1 'resolved main commit' none "$SHA_A" "LATEST_RUN_SHA=$SHA_B; LATEST_RUN_ID=77"
scenario bind-match; put bind-match compare ahead
prepare bind-match 0 PREPARED none "$SHA_A" "LATEST_RUN_SHA=$SHA_A; LATEST_RUN_ID=77"
# A path/tag install resolves nothing, so nothing to bind.
scenario bind-none; put bind-none compare ahead
prepare bind-none 0 PREPARED none "$SHA_A" ":"

# 11. refuse_downgrade per relation (the running build is the stamp's basename).
guard() { # <name> <relation|down> <want exit> <needle|->
  scenario "$1"
  if [ "$2" = down ]; then : >"$tmp/$1/comparefail"; else put "$1" compare "$2"; fi
  prepare "$1" "$3" "$4" "$SHA_B" "$SHA_A" ":"
}
guard guard-behind behind 1 'OLDER'
guard guard-ahead ahead 0 PREPARED
guard guard-identical identical 0 PREPARED
guard guard-diverged diverged 0 'have diverged'
guard guard-compare-down down 0 'could not compare'

# 12. Order: the first attestation pass precedes extraction (zstd), the pinned
#     second pass follows it, and the downgrade compare comes last.
scenario call-order; put call-order compare ahead
prepare call-order 0 PREPARED "$SHA_B" "$SHA_A" ":"
order="$(awk '
  /^gh attestation verify/ && !/--source-digest/ && !a { a = NR }
  /^zstd/ && !z { z = NR }
  /^gh attestation verify.*--source-digest/ && !s { s = NR }
  /^gh api .*\/compare\// && !c { c = NR }
  END { if (a && z && s && c && a < z && z < s && s < c) print "ordered"; else print "BAD a=" a " zstd=" z " sd=" s " cmp=" c }
' "$tmp/call-order/calls")"
OUT="$(cat "$tmp/call-order/calls")"
if [ "$order" = ordered ]; then verdict call-order-sequence ok; else verdict call-order-sequence "$order"; fi

# 13. A bad attestation stops before any extraction.
scenario att-fails; put att-fails compare ahead; : >"$tmp/att-fails/attfail"
prepare att-fails 1 'provenance verification FAILED' none "$SHA_A" ":"
if grep -q '^zstd' "$tmp/att-fails/calls"; then OUT="$(cat "$tmp/att-fails/calls")"; verdict att-fails-no-extract 'extracted before the attestation passed'; else verdict att-fails-no-extract ok; fi

if [ "$fails" -ne 0 ]; then echo "test-selfhost-latest: $fails row(s) FAILED"; exit 1; fi
echo 'test-selfhost-latest: every row PASSED'
