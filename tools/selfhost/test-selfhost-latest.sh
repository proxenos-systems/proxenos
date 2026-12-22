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
case "$(uname -m)" in x86_64 | amd64) HOSTARCH=x86_64 ;; *) HOSTARCH=arm64 ;; esac

cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
echo "gh $*" >>"$FAKE/calls"
R=repos/test/repo
listing() {
  jq -Rn '[inputs | select(length > 0) | split("\t")
    | {sha: .[0], commit: {committer: {date: (.[1] // "2026-10-01T00:00:00Z")}}}]' <"$1"
}
case "$*" in
  "api $R/commits/main --jq .sha")
    [ -e "$FAKE/headfail" ] && exit 1
    cat "$FAKE/head" ;;
  # Listings are "<sha>[<TAB><committer date>]" lines, served as the API's JSON
  # so the production --jq runs; an undated commit predates the push cutover.
  "api $R/commits?sha=main&per_page=100 --jq "*) [ -e "$FAKE/listfail" ] && exit 1
    listing "$FAKE/list" | jq -r "$4" ;;
  # The branch lane: a branch's head and commit listing (one branch per scenario).
  "api $R/branches/"*" --jq .commit.sha")
    [ -e "$FAKE/nobranch" ] && { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
    cat "$FAKE/bhead" ;;
  "api $R/commits?sha="*"&per_page=100 --jq "*) [ -e "$FAKE/listfail" ] && exit 1
    listing "$FAKE/blist" | jq -r "$4" ;;
  "api $R/actions/runs?head_sha="*)
    sha="${2#"$R"/actions/runs?head_sha=}"; sha="${sha%%&*}"
    [ -e "$FAKE/err.$sha" ] && exit 1
    # The real endpoint filters on event= and branch=; fixtures that carry
    # .event / .head_branch are filtered the same way (others pass through), so
    # a query that drops either parameter sees the decoys.
    qe="$(sed -n 's/.*[?&]event=\([^&]*\).*/\1/p' <<<"$2")"
    qb="$(sed -n 's/.*[?&]branch=\([^&]*\).*/\1/p' <<<"$2")"
    serve() { jq -c --arg e "$qe" --arg b "$qb" '.workflow_runs |= map(select(($e == "" or (.event // $e) == $e) and ($b == "" or (.head_branch // $b) == $b)))' "$1" | jq -r "$5"; }
    # The unfiltered query also sees pull_request runs; the main lane's
    # dispatch and push queries do not.
    case "$*" in
      *"event=push&branch=main"* | *"event=workflow_dispatch&branch=main"*) f="$FAKE/runs.$sha" ;;
      *) f="$FAKE/prruns.$sha"; [ -e "$f" ] || f="$FAKE/runs.$sha" ;;
    esac
    [ -e "$f" ] || { echo '{"workflow_runs":[]}' | jq -r "$4"; exit $?; }
    serve "$f" "$@" || exit $?
    # gh --paginate evaluates --jq on each page and fails if a later GET fails.
    case "$*" in
      *" --paginate")
        [ -e "$FAKE/pageerr.$sha" ] && exit 1
        [ ! -e "$f.next" ] || serve "$f.next" "$@" ;;
    esac
    exit 0 ;;
  "api $R/actions/runs/"*"/jobs?per_page=100&filter=latest --jq "*)
    id="${2#"$R"/actions/runs/}"; id="${id%%/*}"
    [ -e "$FAKE/joberr.$id" ] && exit 1
    if [ -e "$FAKE/jobs.$id" ]; then jq -sr "{jobs: .} | $4" "$FAKE/jobs.$id"
    else echo '{"jobs":[]}' | jq -r "$4"; fi ;;
  # Artifact names are independent of the production query, so a wrong name
  # or a missing name filter cannot manufacture its own passing fixture.
  "api $R/actions/runs/"*"/artifacts?per_page=100 --jq "*)
    id="${2#"$R"/actions/runs/}"; id="${id%%/*}"
    [ -e "$FAKE/artifactserr.$id" ] && exit 1
    if [ -e "$FAKE/artifacts.$id" ]; then jq -r "$4" "$FAKE/artifacts.$id" || exit $?
    else
      jq -n --arg arch "$HOSTARCH" '{artifacts: [
        {name: ("proxd-macos-" + $arch), expired: false},
        {name: ("proxd-linux-" + $arch), expired: false}
      ]}' | jq -r "$4" || exit $?
    fi
    case "$*" in
      *" --paginate")
        [ -e "$FAKE/artifactpageerr.$id" ] && exit 1
        [ ! -e "$FAKE/artifacts.$id.next" ] || jq -r "$4" "$FAKE/artifacts.$id.next" || exit $? ;;
    esac
    exit 0 ;;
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
  # run view <id> --repo R --json <fields> --jq <expr>: the run: arm's reads.
  # Metadata and jobs come from fixtures when present; anything else is green.
  "run view "*)
    id="$3"
    case "$7" in
      jobs) if [ -e "$FAKE/jobs.$id" ]; then jq -sr "{jobs: .} | $9" "$FAKE/jobs.$id"; else echo success; fi ;;
      workflowName,*) if [ -e "$FAKE/runview.$id" ]; then jq -r "$9" "$FAKE/runview.$id"; else exit 99; fi ;;
      *) echo success ;;
    esac ;;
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
export STALE_RUN HOSTARCH

fails=0
scenario() { rm -rf "${tmp:?}/$1"; mkdir -p "$tmp/$1"; }
put() { printf '%s\n' "$3" >"$tmp/$1/$2"; }
# Raw API-shaped fixtures let the shim execute the actual production filters.
# run_json <id> <status> <conclusion> [workflow path] [event] [head_branch]: a
# push run on main unless told otherwise, so the shim's event filter keeps a
# fixture from answering the main lane's dispatch AND push queries at once.
run_json() {
  jq -nc --argjson id "$1" --arg status "$2" --arg conclusion "$3" --arg path "${4:-.github/workflows/ci.yml}" \
    --arg event "${5:-push}" --arg branch "${6:-main}" \
    '{id:$id,status:$status,conclusion:(if $conclusion == "" then null else $conclusion end),path:$path,event:$event,head_branch:$branch}'
}
run() { run_json "$3" "$4" "$5" | jq -s '{workflow_runs:.}' >"$tmp/$1/runs.$2"; }
# mainrun <scenario> <sha> <id> <status> <conclusion> <event> [head_branch]
# [workflow path]: appends, so one commit can carry a dispatch AND a push run.
mainrun() {
  run_json "$3" "$4" "$5" "${8:-.github/workflows/ci.yml}" "$6" "${7:-main}" >>"$tmp/$1/runs.$2.lines"
  jq -s '{workflow_runs: .}' "$tmp/$1/runs.$2.lines" >"$tmp/$1/runs.$2"
}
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
# HEAD's run has no macos producer at all: it built no macos bundle, so it is
# neither green nor a failed build.
resolve other-platform macos 0 4002/prev1 'proxd-artifact-macos absent' '' 'passed over'
# ... and the same commit serves linux.
resolve other-platform linux 0 4001/head1 'resolved main HEAD'

# 5. A PR-branch commit carries a green pull_request run of the same workflow;
#    only the dispatch- and push-on-main queries may be asked, so it must not
#    be picked.
scenario pr-noise
put pr-noise head head1; put pr-noise list $'head1\nbranch1\nprev1'
run pr-noise head1 5001 completed failure; job pr-noise 5001 macos failure
run_json 5002 completed success "" pull_request feat/pr | jq -s '{workflow_runs:.}' >"$tmp/pr-noise/prruns.branch1"; job pr-noise 5002 macos success
run pr-noise prev1 5003 completed success; job pr-noise 5003 macos success
resolve pr-noise macos 0 5003/prev1 -

# 6. HEAD has no dispatch or push run registered yet.
scenario head-unregistered
put head-unregistered head head1; put head-unregistered list $'head1\nprev1'
run head-unregistered prev1 6001 completed success; job head-unregistered 6001 macos success
resolve head-unregistered macos 0 6001/prev1 'no workflow_dispatch or push run registered yet' '' 'passed over'

# 7. Nothing green inside the walk limit.
scenario none-green
put none-green head head1; put none-green list $'head1\nprev1\nold1'
run none-green head1 7001 completed failure; job none-green 7001 macos failure
run none-green prev1 7002 completed failure; job none-green 7002 macos failure
# A green commit immediately OUTSIDE the cap makes deleting the cap go red.
run none-green old1 7003 completed success; job none-green 7003 macos success
resolve none-green macos 1 - 'expire after 3 days' 'LATEST_WALK_MAX=2'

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
resolve job-skipped macos 0 9102/prev1 'proxd-artifact-macos skipped' '' 'passed over'

scenario job-missing
put job-missing head head1; put job-missing list $'head1\nprev1'
run job-missing head1 9201 completed success; job job-missing 9201 linux success
run job-missing prev1 9202 completed success; job job-missing 9202 macos success
resolve job-missing macos 0 9202/prev1 'proxd-artifact-macos absent' '' 'passed over'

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
# A commit is one probe however many events it is asked about.
probes="$(sed -n 's/^gh api .*actions\/runs?head_sha=\([^&]*\)&.*/\1/p' "$tmp/probe-limit/calls" | sort -u | wc -l | tr -d ' ')"
if [ "$probes" -eq 100 ]; then verdict probe-limit-count ok; else verdict probe-limit-count "probed $probes commits, expected 100"; fi

# --- on-demand bundles: ci.yml's producers run on a dispatch on main ----------

# HEAD's push run has no producers (a merge builds no bundle); its dispatch run
# does. The dispatch is asked first, and the push query is never made.
scenario dispatch-head
put dispatch-head head head1; put dispatch-head list $'head1\nprev1'
mainrun dispatch-head head1 8001 completed success workflow_dispatch; job dispatch-head 8001 macos success
mainrun dispatch-head head1 8002 completed success push
resolve dispatch-head macos 0 8001/head1 'resolved main HEAD'
OUT="$(cat "$tmp/dispatch-head/calls")"
if grep -q 'head_sha=head1&event=push' "$tmp/dispatch-head/calls"; then verdict dispatch-head-no-push-query 'asked for push runs after a dispatch run resolved'; else verdict dispatch-head-no-push-query ok; fi

# The same commit built both ways (a dispatch on a commit whose push run still
# carried producers): the dispatch build wins.
scenario dispatch-over-push
put dispatch-over-push head head1; put dispatch-over-push list head1
mainrun dispatch-over-push head1 8101 completed success push; job dispatch-over-push 8101 macos success
mainrun dispatch-over-push head1 8102 completed success workflow_dispatch; job dispatch-over-push 8102 macos success
resolve dispatch-over-push macos 0 8102/head1 'resolved main HEAD'

# The realistic walk: merges since the last dispatch have push runs with no
# producer job; the newest dispatched commit is installed, and the message
# says how to build HEAD's.
scenario dispatch-behind
put dispatch-behind head head1; put dispatch-behind list $'head1\nprev1\nold1'
mainrun dispatch-behind head1 8201 completed success push
mainrun dispatch-behind prev1 8202 completed success push
mainrun dispatch-behind old1 8203 completed success push
mainrun dispatch-behind old1 8204 completed success workflow_dispatch; job dispatch-behind 8204 macos success
resolve dispatch-behind macos 0 8204/old1 "gh workflow run ci.yml --ref main"

# A failed dispatch does not hide a green push build of the SAME commit.
scenario dispatch-failed-push-green
put dispatch-failed-push-green head head1; put dispatch-failed-push-green list $'head1\nprev1'
mainrun dispatch-failed-push-green head1 8301 completed failure workflow_dispatch; job dispatch-failed-push-green 8301 macos failure
mainrun dispatch-failed-push-green head1 8302 completed success push; job dispatch-failed-push-green 8302 macos success
mainrun dispatch-failed-push-green prev1 8303 completed success workflow_dispatch; job dispatch-failed-push-green 8303 macos success
resolve dispatch-failed-push-green macos 0 8302/head1 'resolved main HEAD'

# A dispatch of ci.yml from ANOTHER branch at the same sha is not main's build
# (its producers skip, and attestation would refuse its ref anyway).
scenario dispatch-other-branch
put dispatch-other-branch head head1; put dispatch-other-branch list $'head1\nprev1'
mainrun dispatch-other-branch head1 8401 completed success workflow_dispatch feat/x; job dispatch-other-branch 8401 macos success
mainrun dispatch-other-branch prev1 8402 completed success workflow_dispatch; job dispatch-other-branch 8402 macos success
resolve dispatch-other-branch macos 0 8402/prev1 -

# A branch-bundles.yml dispatch on main is not ci.yml's, whatever its jobs say.
scenario dispatch-other-workflow
put dispatch-other-workflow head head1; put dispatch-other-workflow list $'head1\nprev1'
mainrun dispatch-other-workflow head1 8501 completed success workflow_dispatch main .github/workflows/branch-bundles.yml
job dispatch-other-workflow 8501 macos success
mainrun dispatch-other-workflow prev1 8502 completed success workflow_dispatch; job dispatch-other-workflow 8502 macos success
resolve dispatch-other-workflow macos 0 8502/prev1 -

# Nothing dispatched within the walk: the failure names the dispatch to run.
scenario dispatch-none
put dispatch-none head head1; put dispatch-none list $'head1\nprev1'
mainrun dispatch-none head1 8601 completed success push
mainrun dispatch-none prev1 8602 completed success push
resolve dispatch-none macos 1 - "run 'gh workflow run ci.yml --ref main'"

# One verdict per commit across its events (review #650 F2). HEAD's dispatch
# FAILED and its push run's producer was skipped: the reason stays the
# dispatch's, and the commit is passed over once, not once per event.
scenario per-commit-reason
put per-commit-reason head head1; put per-commit-reason list $'head1\nprev1'
mainrun per-commit-reason head1 8701 completed failure workflow_dispatch; job per-commit-reason 8701 macos failure
mainrun per-commit-reason head1 8702 completed success push; job per-commit-reason 8702 macos skipped
mainrun per-commit-reason prev1 8703 completed success workflow_dispatch; job per-commit-reason 8703 macos success
resolve per-commit-reason macos 0 8703/prev1 'run 8701: proxd-artifact-macos failure' '' 'built no'
if grep -Fq 'passed over 1 newer' <<<"$OUT"; then verdict per-commit-reason-counted-once ok
else verdict per-commit-reason-counted-once 'expected the commit passed over exactly once'; fi

# A commit built both ways, both red (a pre-2026-10-14 commit that was also
# dispatched): still ONE build passed over, and HEAD's reason is the
# dispatch's, which the push run's later verdict must not overwrite.
scenario per-commit-two-red
put per-commit-two-red head head1; put per-commit-two-red list $'head1\nprev1'
mainrun per-commit-two-red head1 8711 completed failure workflow_dispatch; job per-commit-two-red 8711 macos failure
mainrun per-commit-two-red head1 8712 completed failure push; job per-commit-two-red 8712 macos cancelled
mainrun per-commit-two-red prev1 8713 completed success push; job per-commit-two-red 8713 macos success
resolve per-commit-two-red macos 0 8713/prev1 'passed over 1 newer' '' 'passed over 2'
if grep -Fq 'run 8711: proxd-artifact-macos failure' <<<"$OUT"; then verdict per-commit-two-red-first-reason ok
else verdict per-commit-two-red-first-reason "HEAD's reason is not the dispatch run's"; fi

# Producer-less push runs (the producer job skipped, or absent) are not
# failed builds: nothing is "passed over" on the way to the dispatch.
scenario producerless-not-red
put producerless-not-red head head1; put producerless-not-red list $'head1\nprev1\nold1'
mainrun producerless-not-red head1 8721 completed success push; job producerless-not-red 8721 macos skipped
mainrun producerless-not-red prev1 8722 completed success push
mainrun producerless-not-red old1 8723 completed success workflow_dispatch; job producerless-not-red 8723 macos success
resolve producerless-not-red macos 0 8723/old1 'push run 8721 built no' '' 'passed over'

# A run still going with NO producer job listed yet (review #650 delta A): the
# producer may be waiting on its needs, so it is a build in progress (passed
# over, spends budget), not a run that built nothing.
scenario in-progress-no-job-is-pending
put in-progress-no-job-is-pending head head1; put in-progress-no-job-is-pending list $'head1\nprev1'
mainrun in-progress-no-job-is-pending head1 8731 in_progress "" workflow_dispatch
mainrun in-progress-no-job-is-pending prev1 8732 completed success workflow_dispatch; job in-progress-no-job-is-pending 8732 macos success
resolve in-progress-no-job-is-pending macos 0 8732/prev1 'run 8731 is in_progress; proxd-artifact-macos not scheduled yet or still building' '' 'built no'
if grep -Fq 'passed over 1 newer' <<<"$OUT"; then verdict in-progress-no-job-counts-as-build ok
else verdict in-progress-no-job-counts-as-build 'an in-progress run with no job yet must count as a build'; fi
# Control: the same empty job list on a COMPLETED run built nothing.
scenario completed-no-job-built-nothing
put completed-no-job-built-nothing head head1; put completed-no-job-built-nothing list $'head1\nprev1'
mainrun completed-no-job-built-nothing head1 8741 completed success workflow_dispatch
mainrun completed-no-job-built-nothing prev1 8742 completed success workflow_dispatch; job completed-no-job-built-nothing 8742 macos success
resolve completed-no-job-built-nothing macos 0 8742/prev1 'workflow_dispatch run 8741 built no' '' 'passed over'

# Push runs after the cutover never carry producers (review #650 delta D): a
# commit committed on or after LATEST_PUSH_PRODUCERS_UNTIL is not asked for
# push runs (post1's fixture would be green if it were); one before it still
# finds its push bundle; HEAD, prepended with no date, asks both events.
scenario push-cutover
put push-cutover head head1
printf '%s\n' head1 $'post1\t2026-10-20T09:00:00Z' $'edge1\t2026-10-16T00:00:00Z' $'pre1\t2026-10-12T09:00:00Z' >"$tmp/push-cutover/list"
mainrun push-cutover head1 8751 completed success push; job push-cutover 8751 macos skipped
mainrun push-cutover post1 8752 completed success push; job push-cutover 8752 macos success
mainrun push-cutover edge1 8753 completed success push; job push-cutover 8753 macos success
mainrun push-cutover pre1 8754 completed success push; job push-cutover 8754 macos success
resolve push-cutover macos 0 8754/pre1 'push run 8751 built no'
OUT="$(cat "$tmp/push-cutover/calls")"
if grep -q 'head_sha=post1&event=push' "$tmp/push-cutover/calls" || grep -q 'head_sha=edge1&event=push' "$tmp/push-cutover/calls"; then
  verdict push-cutover-no-post-cutover-push-call 'asked a post-cutover commit for push runs'
elif ! grep -q 'head_sha=post1&event=workflow_dispatch' "$tmp/push-cutover/calls"; then
  verdict push-cutover-no-post-cutover-push-call 'did not ask the post-cutover commit for dispatch runs'
else verdict push-cutover-no-post-cutover-push-call ok; fi
if grep -q 'head_sha=head1&event=push' "$tmp/push-cutover/calls"; then verdict push-cutover-head-asks-push ok
else verdict push-cutover-head-asks-push 'HEAD (undated) was not asked for push runs'; fi

# The walk budget counts builds, not commits (review #650 F3): 45 merges
# whose push runs built nothing sit above the last dispatch, past the
# 40-build budget, and the dispatch is still found.
scenario budget-skips-producerless
put budget-skips-producerless head head1
{ echo head1; for i in $(seq 1 44); do echo "merge$i"; done; echo dispatched1; } >"$tmp/budget-skips-producerless/list"
mainrun budget-skips-producerless head1 8800 completed success push; job budget-skips-producerless 8800 macos skipped
for i in $(seq 1 44); do
  mainrun budget-skips-producerless "merge$i" "$((8800 + i))" completed success push
  job budget-skips-producerless "$((8800 + i))" macos skipped
done
mainrun budget-skips-producerless dispatched1 8900 completed success workflow_dispatch; job budget-skips-producerless 8900 macos success
resolve budget-skips-producerless macos 0 8900/dispatched1 'push run 8800 built no' '' 'passed over'
# ...while builds that RAN still spend it: 2 red dispatches exhaust a budget of 2.
scenario budget-counts-builds
put budget-counts-builds head head1; put budget-counts-builds list $'head1\nmerge1\nred1\nred2\ngreen1'
mainrun budget-counts-builds head1 8951 completed success push; job budget-counts-builds 8951 macos skipped
mainrun budget-counts-builds merge1 8952 completed success push
mainrun budget-counts-builds red1 8953 completed failure workflow_dispatch; job budget-counts-builds 8953 macos failure
mainrun budget-counts-builds red2 8954 completed failure workflow_dispatch; job budget-counts-builds 8954 macos failure
mainrun budget-counts-builds green1 8955 completed success workflow_dispatch; job budget-counts-builds 8955 macos success
resolve budget-counts-builds macos 1 - 'within 2 main builds' 'LATEST_WALK_MAX=2'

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
guard() { # <name> <relation|down> <want exit> <needle|-> [running stamp] [setup]
  scenario "$1"
  if [ "$2" = down ]; then : >"$tmp/$1/comparefail"; else put "$1" compare "$2"; fi
  prepare "$1" "$3" "$4" "${5:-$SHA_B}" "$SHA_A" "${6:-:}"
}
guard guard-behind behind 1 'OLDER'
guard guard-ahead ahead 0 PREPARED
# One commit can carry two stamps (CI's 7-digit one, a seat's longer one), and
# stamp() refuses only a stamp current or lkg names, so the line says which
# applies: a seat's longer stamp running, the bundle's 7-digit one installs ...
guard guard-identical identical 0 "the bundle's commit is the running build's (aaaaaaa1111); installing it as build aaaaaaa" aaaaaaa1111
# ... while the bundle's own stamp, as current or as lkg, is already installed.
guard guard-identical-current identical 0 "the bundle's commit is the running build's (aaaaaaa), already installed as build aaaaaaa; this run will stop before touching it" aaaaaaa
# shellcheck disable=SC2016 # the setup is eval'd inside the sourced shell
guard guard-identical-lkg identical 0 "the bundle's commit is the running build's (aaaaaaa1111), already installed as build aaaaaaa; this run will stop before touching it" aaaaaaa1111 \
  'ln -sfn proxd-aaaaaaa "$SELFHOST_HOME/bin/lkg"'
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

# --- the branch: lane (resolve_branch_run) ------------------------------------
# One branch per scenario, feat/x (slashed on purpose: the API paths take it raw).
# bhead / blist are its head and commit listing; runs are branch-bundles.yml
# dispatch runs carrying .event / .head_branch so the shim can filter like the API.
BR=feat/x
case "$(uname -s)" in Darwin) HOSTOS=macos ;; *) HOSTOS=linux ;; esac

# bbrun <scenario> <sha> <id> <status> <conclusion> [event] [head_branch] [workflow path]
bbrun() {
  run_json "$3" "$4" "$5" "${8:-.github/workflows/branch-bundles.yml}" \
    | jq -c --arg e "${6:-workflow_dispatch}" --arg b "${7:-$BR}" '. + {event: $e, head_branch: $b}' >>"$tmp/$1/runs.$2.lines"
  jq -s '{workflow_runs: .}' "$tmp/$1/runs.$2.lines" >"$tmp/$1/runs.$2"
}
# bbscenario <name> <head> <listing...>: a branch at <head> with that commit listing.
bbscenario() { local n="$1" h="$2"; shift 2; scenario "$n"; put "$n" bhead "$h"; printf '%s\n' "$@" >"$tmp/$n/blist"; }
# bbartifact <scenario> <id> <expired|absent>: this host's bundle artifact is not live.
bbartifact() {
  case "$3" in
    expired) jq -nc --arg n "proxd-$4-$HOSTARCH" '{artifacts: [{name: $n, expired: true}]}' >"$tmp/$1/artifacts.$2" ;;
    absent) echo '{"artifacts":[]}' >"$tmp/$1/artifacts.$2" ;;
  esac
}
# bbresolve <name> <os> <want exit> <want run/sha|-> <needle|-> [needle2|-] [absent|-]
bbresolve() {
  local name="$1" os="$2" want_exit="$3" want="$4" needle="${5:--}" needle2="${6:--}" absent="${7:--}" why=ok
  drive "$name" "resolve_branch_run $os $BR; echo \"RESOLVED=\$ANCHORED_RUN_ID/\$ANCHORED_RUN_SHA\""
  if [ "$STATUS" -ne "$want_exit" ]; then why="exit $STATUS, expected $want_exit"
  elif [ "$want" != - ] && ! grep -Fq "RESOLVED=$want" <<<"$OUT"; then why="did not resolve $want"
  elif [ "$needle" != - ] && ! grep -Fq -- "$needle" <<<"$OUT"; then why="missing: $needle"
  elif [ "$needle2" != - ] && ! grep -Fq -- "$needle2" <<<"$OUT"; then why="missing: $needle2"
  elif [ "$absent" != - ] && grep -Fq -- "$absent" <<<"$OUT"; then why="unexpected: $absent"
  elif grep -q '^gh run list' "$tmp/$name/calls"; then why="called the run listing"
  fi
  verdict "$name/$os" "$why"
}
DISPATCH_HINT="gh workflow run branch-bundles.yml --ref $BR"

# HEAD was dispatched and bundled: no warning.
bbscenario bb-head-bundled head1 head1 prev1
bbrun bb-head-bundled head1 7001 completed success; job bb-head-bundled 7001 macos success
bbrun bb-head-bundled prev1 7000 completed success; job bb-head-bundled 7000 macos success
bbresolve bb-head-bundled macos 0 7001/head1 "resolved branch:$BR -> run:7001" - 'has no bundle'

# HEAD is newer than the last dispatch: use the older bundled commit, and say so.
bbscenario bb-head-behind head2 head2 head1 prev1
bbrun bb-head-behind head1 7101 completed success; job bb-head-behind 7101 macos success
bbresolve bb-head-behind macos 0 7101/head1 "HEAD head2 has no bundle for this platform" "bundled commit head1 (run 7101)"

# Nothing dispatched: both ways out are named, and the listing is not consulted.
bbscenario bb-none-bundled head1 head1 prev1
bbresolve bb-none-bundled macos 1 - "$DISPATCH_HINT" "--from run:<id>"

# Rebased after dispatching: the dispatched sha is off the branch, so its run is never reached.
bbscenario bb-rebased-away new1 new1 new0
bbrun bb-rebased-away old1 7201 completed success; job bb-rebased-away 7201 macos success
bbresolve bb-rebased-away macos 1 - "no longer on the branch" "--from run:<id>"
OUT="$(cat "$tmp/bb-rebased-away/calls")"
if grep -q 'head_sha=old1' "$tmp/bb-rebased-away/calls"; then verdict bb-rebased-away-unprobed 'probed a commit that is not on the branch'; else verdict bb-rebased-away-unprobed ok; fi

# Deleted branch: the head read 404s.
bbscenario bb-branch-missing head1 head1; : >"$tmp/bb-branch-missing/nobranch"
bbresolve bb-branch-missing macos 1 - "was deleted" "--from run:<id>"

# A probe error is fatal, never a skip to an older green bundle.
bbscenario bb-api-error head1 head1 prev1; : >"$tmp/bb-api-error/err.head1"
bbrun bb-api-error prev1 7301 completed success; job bb-api-error 7301 macos success
bbresolve bb-api-error macos 1 - "cannot read the CI runs for branch '$BR' commit head1"

# A green dispatch run on the SAME sha from another branch is not this branch's.
bbscenario bb-decoy-branch head1 head1 prev1
bbrun bb-decoy-branch head1 7401 completed success workflow_dispatch other/branch; job bb-decoy-branch 7401 macos success
bbrun bb-decoy-branch prev1 7402 completed success; job bb-decoy-branch 7402 macos success
bbresolve bb-decoy-branch macos 0 7402/prev1

# A non-dispatch run of the same workflow on the same sha and branch is ignored.
bbscenario bb-decoy-event head1 head1 prev1
bbrun bb-decoy-event head1 7501 completed success push; job bb-decoy-event 7501 macos success
bbrun bb-decoy-event prev1 7502 completed success; job bb-decoy-event 7502 macos success
bbresolve bb-decoy-event macos 0 7502/prev1

# Exact-name contract: another platform's green job does not count.
bbscenario bb-other-platform head1 head1 prev1
bbrun bb-other-platform head1 7601 completed success; job bb-other-platform 7601 macos success; job bb-other-platform 7601 linux failure
bbrun bb-other-platform prev1 7602 completed success; job bb-other-platform 7602 macos failure; job bb-other-platform 7602 linux success
bbresolve bb-other-platform macos 0 7601/head1
bbresolve bb-other-platform linux 0 7602/prev1 "HEAD head1 has no bundle"

# Branch bundles are kept 3 days: a green job whose artifact expired is "no bundle".
bbscenario bb-artifact-expired head1 head1 prev1
bbrun bb-artifact-expired head1 7701 completed success; job bb-artifact-expired 7701 macos success; bbartifact bb-artifact-expired 7701 expired macos
bbrun bb-artifact-expired prev1 7702 completed success; job bb-artifact-expired 7702 macos success
bbresolve bb-artifact-expired macos 0 7702/prev1 "expired or was never uploaded" "1 build(s) without a live bundle passed over"
# ...and a run whose artifact list has no such bundle at all is the same.
bbscenario bb-artifact-absent head1 head1 prev1
bbrun bb-artifact-absent head1 7711 completed success; job bb-artifact-absent 7711 macos success; bbartifact bb-artifact-absent 7711 absent macos
bbrun bb-artifact-absent prev1 7712 completed success; job bb-artifact-absent 7712 macos success
bbresolve bb-artifact-absent macos 0 7712/prev1
# Nothing live left: the message names the expired run and the way out.
bbscenario bb-artifact-expired-only head1 head1 prev1
bbrun bb-artifact-expired-only head1 7721 completed success; job bb-artifact-expired-only 7721 macos success; bbartifact bb-artifact-expired-only 7721 expired macos
bbresolve bb-artifact-expired-only macos 1 - "head1 (run 7721), has no live bundle" "$DISPATCH_HINT"

# A live artifact with the wrong name must not make this platform installable.
bbscenario bb-artifact-wrong-name head1 head1 prev1
bbrun bb-artifact-wrong-name head1 7731 completed success; job bb-artifact-wrong-name 7731 macos success
jq -nc --arg n "proxd-macos-$HOSTARCH-extra" '{artifacts: [{name: $n, expired: false}]}' >"$tmp/bb-artifact-wrong-name/artifacts.7731"
bbrun bb-artifact-wrong-name prev1 7732 completed success; job bb-artifact-wrong-name 7732 macos success
bbresolve bb-artifact-wrong-name macos 0 7732/prev1

# An artifact API error is fatal, even when an older bundle would be live.
bbscenario bb-artifacts-unreadable head1 head1 prev1
bbrun bb-artifacts-unreadable head1 7741 completed success; job bb-artifacts-unreadable 7741 macos success
: >"$tmp/bb-artifacts-unreadable/artifactserr.7741"
bbrun bb-artifacts-unreadable prev1 7742 completed success; job bb-artifacts-unreadable 7742 macos success
bbresolve bb-artifacts-unreadable macos 1 - 'cannot read the artifacts of run 7741'

# A run can have more than 100 artifacts: its bundle may be on page two.
bbscenario bb-artifacts-next-page head1 head1 prev1
bbrun bb-artifacts-next-page head1 7751 completed success; job bb-artifacts-next-page 7751 macos success
jq -nc '{total_count: 101, artifacts: [range(100) | {name: ("other-" + tostring), expired: false}]}' >"$tmp/bb-artifacts-next-page/artifacts.7751"
jq -nc --arg n "proxd-macos-$HOSTARCH" '{total_count: 101, artifacts: [{name: $n, expired: false}]}' >"$tmp/bb-artifacts-next-page/artifacts.7751.next"
bbrun bb-artifacts-next-page prev1 7752 completed success; job bb-artifacts-next-page 7752 macos success
bbresolve bb-artifacts-next-page macos 0 7751/head1

# Failure on a later page stays fatal, even if page one had a live bundle.
bbscenario bb-artifacts-next-page-error head1 head1 prev1
bbrun bb-artifacts-next-page-error head1 7761 completed success; job bb-artifacts-next-page-error 7761 macos success
jq -nc --arg n "proxd-macos-$HOSTARCH" '{total_count: 101, artifacts: ([{name: $n, expired: false}] + [range(99) | {name: ("other-" + tostring), expired: false}])}' >"$tmp/bb-artifacts-next-page-error/artifacts.7761"
: >"$tmp/bb-artifacts-next-page-error/artifactpageerr.7761"
bbrun bb-artifacts-next-page-error prev1 7762 completed success; job bb-artifacts-next-page-error 7762 macos success
bbresolve bb-artifacts-next-page-error macos 1 - 'cannot read the artifacts of run 7761'

# An expired namesake does not hide a live artifact of the same name.
bbscenario bb-artifact-mixed-states head1 head1
bbrun bb-artifact-mixed-states head1 7771 completed success; job bb-artifact-mixed-states 7771 macos success
jq -nc --arg n "proxd-macos-$HOSTARCH" '{artifacts: [{name: $n, expired: true}, {name: $n, expired: false}]}' >"$tmp/bb-artifact-mixed-states/artifacts.7771"
bbresolve bb-artifact-mixed-states macos 0 7771/head1

# The inner continue skips the expired run, not the whole commit.
bbscenario bb-expired-run-same-commit head1 head1 prev1
bbrun bb-expired-run-same-commit head1 7781 completed success; job bb-expired-run-same-commit 7781 macos success; bbartifact bb-expired-run-same-commit 7781 expired macos
bbrun bb-expired-run-same-commit head1 7782 completed success; job bb-expired-run-same-commit 7782 macos success
bbrun bb-expired-run-same-commit prev1 7783 completed success; job bb-expired-run-same-commit 7783 macos success
bbresolve bb-expired-run-same-commit macos 0 7782/head1

# The same walker serves `latest`: an expired main bundle is skipped there too.
scenario latest-artifact-expired
put latest-artifact-expired head head1; put latest-artifact-expired list $'head1\nprev1'
run latest-artifact-expired head1 7801 completed success; job latest-artifact-expired 7801 macos success
bbartifact latest-artifact-expired 7801 expired macos
run latest-artifact-expired prev1 7802 completed success; job latest-artifact-expired 7802 macos success
resolve latest-artifact-expired macos 0 7802/prev1 'has no green proxd-artifact-macos'

# Pagination and later-page failures also apply to the attested main lane.
scenario latest-artifacts-next-page
put latest-artifacts-next-page head head1; put latest-artifacts-next-page list $'head1\nprev1'
run latest-artifacts-next-page head1 7811 completed success; job latest-artifacts-next-page 7811 macos success
jq -nc '{total_count: 101, artifacts: [range(100) | {name: ("other-" + tostring), expired: false}]}' >"$tmp/latest-artifacts-next-page/artifacts.7811"
jq -nc --arg n "proxd-macos-$HOSTARCH" '{total_count: 101, artifacts: [{name: $n, expired: false}]}' >"$tmp/latest-artifacts-next-page/artifacts.7811.next"
run latest-artifacts-next-page prev1 7812 completed success; job latest-artifacts-next-page 7812 macos success
resolve latest-artifacts-next-page macos 0 7811/head1 'resolved main HEAD'

scenario latest-artifacts-next-page-error
put latest-artifacts-next-page-error head head1; put latest-artifacts-next-page-error list $'head1\nprev1'
run latest-artifacts-next-page-error head1 7821 completed success; job latest-artifacts-next-page-error 7821 macos success
jq -nc --arg n "proxd-macos-$HOSTARCH" '{total_count: 101, artifacts: ([{name: $n, expired: false}] + [range(99) | {name: ("other-" + tostring), expired: false}])}' >"$tmp/latest-artifacts-next-page-error/artifacts.7821"
: >"$tmp/latest-artifacts-next-page-error/artifactpageerr.7821"
run latest-artifacts-next-page-error prev1 7822 completed success; job latest-artifacts-next-page-error 7822 macos success
resolve latest-artifacts-next-page-error macos 1 - 'cannot read the artifacts of run 7821'

# bb-handoff: fetch_artifact branch:<n> resolves, then runs the unchanged run: arm.
bb_handoff() { # <name> <ack 0|1> <manifest sha> <want exit> <needle> [absent]
  local name="$1" ack="$2" msha="$3" want_exit="$4" needle="$5" absent="${6:--}" why=ok
  bbscenario "$name" "$SHA_A" "$SHA_A"
  put "$name" download-id 7901
  bbrun "$name" "$SHA_A" 7901 completed success; job "$name" 7901 "$HOSTOS" success
  jq -nc --arg s "$SHA_A" --arg b "$BR" '{workflowName: "Branch bundles", headBranch: $b, headSha: $s}' >"$tmp/$name/runview.7901"
  drive "$name" "$BUNDLE
    mk $msha
    ACK_UNATTESTED=$ack
    fetch_artifact branch:$BR
    prepare_artifact \"\$FETCHED_TARBALL\"
    echo HANDED=\$ARTIFACT_RUN_ID/\$ARTIFACT_RUN_SHA/\$ARTIFACT_UNATTESTED"
  if [ "$STATUS" -ne "$want_exit" ]; then why="exit $STATUS, expected $want_exit"
  elif ! grep -Fq -- "$needle" <<<"$OUT"; then why="missing: $needle"
  elif [ "$absent" != - ] && grep -Fq -- "$absent" "$tmp/$name/calls"; then why="unexpected call: $absent"
  elif grep -q '^gh run list' "$tmp/$name/calls"; then why="called the run listing"
  fi
  verdict "$name" "$why"
}
bb_handoff bb-handoff 1 "$SHA_A" 0 "HANDED=7901/$SHA_A/1"
bb_handoff bb-handoff-noack 0 "$SHA_A" 1 'refusing run 7901' 'run download'
bb_handoff bb-handoff-mismatch 1 "$SHA_B" 1 'wrong artifact for this run'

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
