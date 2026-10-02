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

# Test-only dependency: execute the production --jq expressions against JSON,
# rather than manufacturing their output (which cannot test those expressions).
command -v jq >/dev/null 2>&1 || { echo "test-selfhost-latest: jq is required" >&2; exit 1; }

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
  "api $R/commits?sha=main&per_page=100 --jq .[].sha") [ -e "$FAKE/listfail" ] && exit 1
    cat "$FAKE/list" ;;
  "api $R/actions/runs?head_sha="*)
    sha="${2#"$R"/actions/runs?head_sha=}"; sha="${sha%%&*}"
    [ -e "$FAKE/err.$sha" ] && exit 1
    # The unfiltered query also sees pull_request runs; the push+main one does not.
    case "$*" in
      *"event=push&branch=main"*) f="$FAKE/runs.$sha" ;;
      *) f="$FAKE/prruns.$sha"; [ -e "$f" ] || f="$FAKE/runs.$sha" ;;
    esac
    [ -e "$f" ] || { echo '{"workflow_runs":[]}' | jq -r "$4"; exit $?; }
    jq -r "$4" "$f" || exit $?
    # gh --paginate evaluates --jq on each page and fails if a later GET fails.
    case "$*" in
      *" --paginate")
        [ -e "$FAKE/pageerr.$sha" ] && exit 1
        [ ! -e "$f.next" ] || jq -r "$4" "$f.next" ;;
    esac
    exit 0 ;;
  "api $R/actions/runs/"*"/jobs?per_page=100&filter=latest --jq "*)
    id="${2#"$R"/actions/runs/}"; id="${id%%/*}"
    [ -e "$FAKE/joberr.$id" ] && exit 1
    if [ -e "$FAKE/jobs.$id" ]; then jq -sr "{jobs: .} | $4" "$FAKE/jobs.$id"
    else echo '{"jobs":[]}' | jq -r "$4"; fi ;;
  "api $R/compare/"*)
    [ -e "$FAKE/comparefail" ] && exit 1
    cat "$FAKE/compare" ;;
  "attestation verify "*)
    [ -e "$FAKE/attfail" ] && exit 1
    exit 0 ;;
  "run download "*)
    [ "$4" = --repo ] && [ "$5" = test/repo ] && [ "$6" = --name ] && [ "$8" = --dir ] || exit 99
    [ "$3" = "$(cat "$FAKE/download-id")" ] || exit 1
    cp "$FAKE/bundle.tar" "$9/$7-fixture.tar.zst" ;;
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
# Raw API-shaped fixtures let the shim execute the actual production filters.
run_json() {
  jq -nc --argjson id "$1" --arg status "$2" --arg conclusion "$3" --arg path "${4:-.github/workflows/ci.yml}" \
    '{id:$id,status:$status,conclusion:(if $conclusion == "" then null else $conclusion end),path:$path}'
}
run() { run_json "$3" "$4" "$5" | jq -s '{workflow_runs:.}' >"$tmp/$1/runs.$2"; }
job() {
  jq -nc --arg name "proxd-artifact-$3" --arg conclusion "$4" \
    '{name:$name,conclusion:(if $conclusion == "" then null else $conclusion end)}' >>"$tmp/$1/jobs.$2"
}

# drive <scenario> <bash snippet>: run the snippet with selfhost sourced and the
# fake gh first on PATH. Sets OUT (stdout+stderr) and STATUS.
drive() {
  local fake="$tmp/$1"
  : >"$fake/calls"
  # shellcheck disable=SC2016 # evaluated by the child bash, not this shell
  OUT="$(PATH="$tmp/bin:$PATH" FAKE="$fake" SELFHOST_GH_REPO=test/repo \
    SELFHOST_HOME="$fake/home" SELFHOST_ALLOW_UNATTESTED=0 SELFHOST_ALLOW_DOWNGRADE=0 \
    SELFHOST_ARTIFACT='' SELFHOST_ARTIFACT_REF='' SELFHOST_ARTIFACT_TAG='' "$BASH" -c 'source "$1"; shift; eval "$1"' _ "$SELFHOST" "$2" 2>&1)"
  STATUS=$?
}
verdict() { # <name> <ok|msg>
  if [ "$2" = ok ]; then printf 'PASS  %s\n' "$1"
  else
    printf 'FAIL  %s (%s)\n' "$1" "$2"; fails=$((fails + 1))
    while IFS= read -r l; do printf '    | %s\n' "$l"; done <<<"$OUT"
  fi
}
# resolve <name> <os> <want exit> <want run id|-> <needle|-> [setup] [absent]: one resolver row.
resolve() {
  local name="$1" os="$2" want_exit="$3" want_run="$4" needle="$5" why=ok
  drive "$name" "${6:-:}; resolve_latest_run $os; echo \"RESOLVED=\$LATEST_RUN_ID/\$LATEST_RUN_SHA\""
  if [ "$STATUS" -ne "$want_exit" ]; then why="exit $STATUS, expected $want_exit"
  elif [ "$want_run" != - ] && ! grep -Fq "RESOLVED=$want_run" <<<"$OUT"; then why="did not resolve $want_run"
  elif [ "$needle" != - ] && ! grep -Fq -- "$needle" <<<"$OUT"; then why="missing: $needle"
  elif [ -n "${7:-}" ] && grep -Fq -- "$7" <<<"$OUT"; then why="unexpected: $7"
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
job other-platform 4001 linux success
job other-platform 4001 macos-extra success
run other-platform prev1 4002 completed success; job other-platform 4002 macos success
resolve other-platform macos 0 4002/prev1 'passed over 1'
# ... and the same commit serves linux.
resolve other-platform linux 0 4001/head1 'resolved main HEAD'

# 5. A PR-branch commit carries a green pull_request run of the same workflow;
#    only the push-on-main query may be asked, so it must not be picked.
scenario pr-noise
put pr-noise head head1; put pr-noise list $'head1\nbranch1\nprev1'
run pr-noise head1 5001 completed failure; job pr-noise 5001 macos failure
run_json 5002 completed success | jq -s '{workflow_runs:.}' >"$tmp/pr-noise/prruns.branch1"; job pr-noise 5002 macos success
run pr-noise prev1 5003 completed success; job pr-noise 5003 macos success
resolve pr-noise macos 0 5003/prev1 -

# 6. HEAD has no push run registered yet.
scenario head-unregistered
put head-unregistered head head1; put head-unregistered list $'head1\nprev1'
run head-unregistered prev1 6001 completed success; job head-unregistered 6001 macos success
resolve head-unregistered macos 0 6001/prev1 'no push run registered yet' '' 'passed over'

# 7. Nothing green inside the walk limit.
scenario none-green
put none-green head head1; put none-green list $'head1\nprev1\nold1'
run none-green head1 7001 completed failure; job none-green 7001 macos failure
run none-green prev1 7002 completed failure; job none-green 7002 macos failure
# A green commit immediately OUTSIDE the cap makes deleting the cap go red.
run none-green old1 7003 completed success; job none-green 7003 macos success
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

# Additional API shapes and failure paths introduced by commit anchoring.
scenario job-skipped
put job-skipped head head1; put job-skipped list $'head1\nprev1'
run job-skipped head1 9101 completed failure; job job-skipped 9101 macos skipped
run job-skipped prev1 9102 completed success; job job-skipped 9102 macos success
resolve job-skipped macos 0 9102/prev1 'proxd-artifact-macos skipped'

scenario job-missing
put job-missing head head1; put job-missing list $'head1\nprev1'
run job-missing head1 9201 completed success; job job-missing 9201 linux success
run job-missing prev1 9202 completed success; job job-missing 9202 macos success
resolve job-missing macos 0 9202/prev1 'has no finished proxd-artifact-macos job'

scenario job-green-building
put job-green-building head head1; put job-green-building list head1
run job-green-building head1 9301 in_progress ""; job job-green-building 9301 macos success
resolve job-green-building macos 0 9301/head1 'resolved main HEAD'

scenario wrong-workflow
put wrong-workflow head head1; put wrong-workflow list head1
# A newer run of another workflow must not hide this commit's green CI run.
{ run_json 9400 completed success .github/workflows/tracker.yml; run_json 9401 completed success; } \
  | jq -s '{workflow_runs:.}' >"$tmp/wrong-workflow/runs.head1"
# Both jobs are green: skipping a failing decoy would no longer prove filtering.
job wrong-workflow 9400 macos success; job wrong-workflow 9401 macos success
resolve wrong-workflow macos 0 9401/head1 'resolved main HEAD'

scenario multiple-runs
put multiple-runs head head1; put multiple-runs list $'head1\nprev1'
# Re-runs retain their ID. Separate pushes can still revisit the same SHA,
# e.g. main moving away and then back to it; neither run may hide the other.
{ run_json 9451 completed failure; run_json 9452 completed success; } \
  | jq -s '{workflow_runs:.}' >"$tmp/multiple-runs/runs.head1"
job multiple-runs 9451 macos failure; job multiple-runs 9452 macos success
run multiple-runs prev1 9453 completed success; job multiple-runs 9453 macos success
resolve multiple-runs macos 0 9452/head1 'resolved main HEAD'
# If the first run is green, prefer it and never probe the second run.
job multiple-runs 9451 linux success; : >"$tmp/multiple-runs/joberr.9452"
resolve multiple-runs linux 0 9451/head1 'resolved main HEAD'

scenario runs-next-page
put runs-next-page head head1; put runs-next-page list $'head1\nprev1'
# Fill page one with 30 other workflow runs, as the endpoint's default size.
for id in $(seq 1 30); do run_json "$id" completed success .github/workflows/tracker.yml; done \
  | jq -s '{workflow_runs:.}' >"$tmp/runs-next-page/runs.head1"
run_json 9461 completed success | jq -s '{workflow_runs:.}' >"$tmp/runs-next-page/runs.head1.next"
job runs-next-page 9461 macos success
run runs-next-page prev1 9462 completed success; job runs-next-page 9462 macos success
resolve runs-next-page macos 0 9461/head1 'resolved main HEAD'

scenario runs-next-page-error
put runs-next-page-error head head1; put runs-next-page-error list head1
run runs-next-page-error head1 9471 completed success; job runs-next-page-error 9471 macos success
: >"$tmp/runs-next-page-error/pageerr.head1"
resolve runs-next-page-error macos 1 - 'cannot read the CI runs for main commit head1'

scenario list-unreadable
put list-unreadable head head1; : >"$tmp/list-unreadable/listfail"
resolve list-unreadable macos 1 - "cannot list main's recent commits"

scenario jobs-unreadable
put jobs-unreadable head head1; put jobs-unreadable list $'head1\nprev1'
run jobs-unreadable head1 9501 completed success; : >"$tmp/jobs-unreadable/joberr.9501"
run jobs-unreadable prev1 9502 completed success; job jobs-unreadable 9502 macos success
resolve jobs-unreadable macos 1 - 'cannot read the jobs of run 9501'

scenario list-empty
put list-empty head head1; put list-empty list ""
run list-empty head1 9601 completed success; job list-empty 9601 macos success
resolve list-empty macos 0 9601/head1 'resolved main HEAD'

scenario head-absent
put head-absent head head1; put head-absent list prev1
run head-absent head1 9701 completed success; job head-absent 9701 macos success
run head-absent prev1 9702 completed success; job head-absent 9702 macos success
resolve head-absent macos 0 9701/head1 'resolved main HEAD'

scenario head-empty
put head-empty head ""; put head-empty list head1
run head-empty head1 9801 completed success; job head-empty 9801 macos success
resolve head-empty macos 1 - 'empty answer'

scenario head-deduped
put head-deduped head head1; put head-deduped list $'head1\nhead1\nprev1'
run head-deduped head1 9901 completed failure; job head-deduped 9901 macos failure
run head-deduped prev1 9902 completed success; job head-deduped 9902 macos success
resolve head-deduped macos 0 9902/prev1 'passed over 1' 'LATEST_WALK_MAX=2'

scenario dense-history
put dense-history head head1
{ echo head1; for i in $(seq 1 40); do echo "branch$i"; done; echo prev1; } >"$tmp/dense-history/list"
run dense-history head1 9951 completed failure; job dense-history 9951 macos failure
run dense-history prev1 9952 completed success; job dense-history 9952 macos success
resolve dense-history macos 0 9952/prev1 'passed over 1'

scenario probe-limit
put probe-limit head head1
# HEAD absent from the 100-entry listing: its prepend still consumes one probe.
{ for i in $(seq 1 99); do echo "branch$i"; done; echo prev1; } >"$tmp/probe-limit/list"
run probe-limit head1 9961 completed failure; job probe-limit 9961 macos failure
run probe-limit prev1 9962 completed success; job probe-limit 9962 macos success
resolve probe-limit macos 1 - '100 total commit probes'
OUT="$(cat "$tmp/probe-limit/calls")"
probes="$(awk '/^gh api .*actions\/runs\?head_sha=/ { n++ } END { print n+0 }' "$tmp/probe-limit/calls")"
if [ "$probes" -eq 100 ]; then verdict probe-limit-count ok; else verdict probe-limit-count "probed $probes commits, expected 100"; fi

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
  elif [ "$want_exit" -eq 0 ] && ! grep -Fxq PREPARED <<<"$OUT"; then why="exited successfully without preparing the bundle"
  elif [ "$needle" != - ] && ! grep -Fq -- "$needle" <<<"$OUT"; then why="missing: $needle"
  fi
  verdict "$name" "$why"
}
SHA_A=aaaaaaa1111111111111111111111111111111aa
SHA_B=bbbbbbb2222222222222222222222222222222bb

# Connect the actual fetch arm to prepare_artifact; separate function tests
# would miss a subshell losing the globals between resolution and preparation.
fetch_prepare() {
  local name="$1" manifest_sha="$2" want_exit="$3" needle="$4" why=ok
  scenario "$name"
  put "$name" head "$SHA_A"; put "$name" list "$SHA_A"
  put "$name" download-id 9971
  run "$name" "$SHA_A" 9971 completed success
  job "$name" 9971 macos success; job "$name" 9971 linux success
  drive "$name" "$BUNDLE
    mk $manifest_sha
    fetch_artifact latest
    prepare_artifact \"\$FETCHED_TARBALL\"
    echo FETCHED=\$LATEST_RUN_ID/\$LATEST_RUN_SHA"
  if [ "$STATUS" -ne "$want_exit" ]; then why="exit $STATUS, expected $want_exit"
  elif ! grep -Fq -- "$needle" <<<"$OUT"; then why="missing: $needle"
  elif grep -q '^gh run list' "$tmp/$name/calls"; then why="called the run listing"
  fi
  verdict "$name" "$why"
}
fetch_prepare fetch-bind-match "$SHA_A" 0 "FETCHED=9971/$SHA_A"
fetch_prepare fetch-bind-mismatch "$SHA_B" 1 'resolved main commit'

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
order="$(awk -v digest="$SHA_A" '
  function pins(expect_digest,    i,r,w,f,d) {
    for (i=1; i<NF; i++) {
      if ($i == "--repo" && $(i+1) == "test/repo") r=1
      if ($i == "--signer-workflow" && $(i+1) == "test/repo/.github/workflows/ci.yml") w=1
      if ($i == "--source-ref" && $(i+1) == "refs/heads/main") f=1
      if ($i == "--source-digest" && $(i+1) == digest) d=1
    }
    return r && w && f && (!expect_digest || d)
  }
  /^gh attestation verify/ && !/--source-digest/ && !a { a = NR; ap = pins(0) }
  /^zstd/ && !z { z = NR }
  /^gh attestation verify.*--source-digest/ && !s { s = NR; sp = pins(1) }
  /^gh api .*\/compare\// && !c { c = NR }
  END { if (a && z && s && c && a < z && z < s && s < c && ap && sp) print "ordered"; else print "BAD a=" a " zstd=" z " sd=" s " cmp=" c " first-pins=" ap " second-pins=" sp }
' "$tmp/call-order/calls")"
OUT="$(cat "$tmp/call-order/calls")"
if [ "$order" = ordered ]; then verdict call-order-sequence ok; else verdict call-order-sequence "$order"; fi

# 13. A bad attestation stops before any extraction.
scenario att-fails; put att-fails compare ahead; : >"$tmp/att-fails/attfail"
prepare att-fails 1 'provenance verification FAILED' none "$SHA_A" ":"
if grep -q '^zstd' "$tmp/att-fails/calls"; then OUT="$(cat "$tmp/att-fails/calls")"; verdict att-fails-no-extract 'extracted before the attestation passed'; else verdict att-fails-no-extract ok; fi

# Executing via stdin has no BASH_SOURCE[0]; it must still dispatch help.
# Only help is exercised, with a temporary home and no daemon/service calls.
scenario stdin-help
OUT="$(SELFHOST_HOME="$tmp/stdin-help/home" "$BASH" -s -- help <"$SELFHOST" 2>&1)"
STATUS=$?
if [ "$STATUS" -eq 0 ] && grep -Fq 'selfhost — manage' <<<"$OUT" && ! grep -q 'unbound variable' <<<"$OUT"; then
  verdict stdin-help ok
else verdict stdin-help "exit $STATUS, expected help without shell errors"; fi

if [ "$fails" -ne 0 ]; then echo "test-selfhost-latest: $fails row(s) FAILED"; exit 1; fi
echo 'test-selfhost-latest: every row PASSED'
