#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# gortyn/2.3 C10 (P2-13) — the local-baseline collection runner.
#
# Runs from the repo root on ONE host (thor, or odin's rsynced tree). Every
# leg is an ordinary, always-on test; what this adds is COLLECTION at the
# baseline knobs: the measurement JSON the rigs emit when
# PROXENOS_SPIKE_EVIDENCE_DIR is set, renamed into the `M2.3-<host>-*`
# transcript convention beside the teed nextest output, the two tool
# self-tests, and a sidecar recording what tree and toolchain produced the
# numbers. assemble-m23-record.mjs turns these inputs into the JSONL record,
# and validate-m23-evidence.mjs checks it; nothing here computes a verdict,
# and nothing here asserts a latency.
#
#   tools/gortyn-m23/run-baselines.sh [out-dir]   # default: docs/prds/gortyn/results/transcripts
#   tools/gortyn-m23/run-baselines.sh --self-test # hermetic pipeline accounting
#
# Knobs (all recorded in the sidecar):
#   PROXENOS_BASELINE_SAMPLES   dials per boot / samples per run   (default 30)
#   PROXENOS_BASELINE_BOOTS     G5 pairs booted = cold samples     (default 5)
#   PROXENOS_BASELINE_HEAD      the commit, for a tree without .git (odin's
#                               rsynced tree); PROXENOS_BASELINE_TREE_CLEAN
#                               (true|false) and PROXENOS_BASELINE_DIRTY (a
#                               JSON array of paths) likewise. All three are
#                               read from git when the tree has one.
#
# Two properties this runner exists to guarantee:
#   1. `proxenos-ssh` is BUILT before the e2e legs run. `cargo nextest run
#      -p proxenos-daemon` builds proxd, not the client; the rigs self-skip
#      when the client is not beside proxd (and after a discriminate splice
#      of a bin crate the stale binary is the one that gets measured). The
#      build is the fix; the `skip:` grep below is the backstop.
#   2. A self-skip inside a green run FAILS the collection. nextest hides a
#      passing test's stderr, so the legs run `--no-capture` (which also
#      serializes them — one test at a time is what a latency baseline wants
#      anyway) and any `skip:` line in the teed output is a hard failure.
#   3. No evidence is published until every leg passes and a second tree
#      identity capture matches the first. A source edit during the run cannot
#      inherit the clean start-of-run sidecar — on a tree WITH .git. On a tree
#      without one (odin's rsynced copy) both captures are the operator's
#      PROXENOS_BASELINE_* constants and the comparison is vacuous: there the
#      fleet lock is what excludes a mid-run rsync, and the sidecar says only
#      what the operator told it.
#   4. Publication is last and the sidecar is installed last: a failure keeps
#      the staging directory (its path is printed) for diagnosis instead of
#      deleting the run, and an interrupted publication can leave old+new
#      transcripts but never a sidecar over them. The out-dir must be
#      committed or checked out between runs — the default out-dir is tracked,
#      so a previous run's uncommitted output IS a dirty tree.
set -euo pipefail

check_pipeline_statuses() {
  local label="$1"
  shift
  local index=0 status
  for status in "$@"; do
    if [[ "$status" != 0 ]]; then
      echo "error: $label pipeline stage $index exited $status" >&2
      return "$status"
    fi
    index=$((index + 1))
  done
}

normalize_knob() {
  local name="$1" value="$2" minimum="$3"
  if [[ -z "$value" || "$value" == *[!0-9]* || ${#value} -gt 9 ]]; then
    echo "error: $name must be a decimal integer ≥ $minimum (got $value)" >&2
    return 2
  fi
  value=$((10#$value))
  if ((value < minimum)); then
    echo "error: $name must be ≥ $minimum (got $value)" >&2
    return 2
  fi
  printf '%d\n' "$value"
}

js_runtime_version() {
  local runtime="$1" version
  if ! version="$("$runtime" --version 2>/dev/null)"; then
    echo "error: $runtime --version failed" >&2
    return 2
  fi
  version="${version%%$'\n'*}"
  version="${version%$'\r'}"
  if [[ -z "$version" ]]; then
    echo "error: $runtime --version printed nothing" >&2
    return 2
  fi
  printf '%s (%s)\n' "$version" "${runtime##*/}"
}

check_tree_identity_unchanged() {
  local before="$1" after="$2"
  if cmp -s "$before" "$after"; then
    return 0
  fi
  echo "error: repository identity changed during baseline collection:" >&2
  diff "$before" "$after" >&2 || true
  return 1
}

# Publish one complete evidence set from `stage` into `out` as `prefix-*`:
# copy everything into a staging directory ON the output filesystem, remove
# the old sidecar, rename each artifact (same-directory `mv` is one rename),
# and install the new sidecar last — so no interruption can pair a partial
# new set with a sidecar. The staging directory is gitignored (a killed
# publication must not dirty the next run's tree). Every step returns its
# own failure: `set -e` is suspended inside an `if`/`&&` context, which is
# exactly where the self-test drives the failing rename.
publish_evidence() {
  local stage="$1" out="$2" prefix="$3"
  shift 3
  local f
  publish_stage="$(mktemp -d "$out/.$(basename "$prefix").publish.XXXXXX")" || return 1
  for f in "$@" run.json; do
    cp "$stage/$f" "$publish_stage/$f" || return 1
  done
  rm -f "$prefix-run.json" || return 1
  for f in "$@"; do
    mv -f "$publish_stage/$f" "$prefix-$f" || return 1
  done
  mv -f "$publish_stage/run.json" "$prefix-run.json" || return 1
  rmdir "$publish_stage" || return 1
  publish_stage=""
}

# The EXIT trap's body: a publication stage never survives; the collection
# stage survives a FAILED run (an hour of live-SSH evidence and both identity
# captures are what a diagnosis needs) and is removed after a successful one.
finish_collection() {
  local rc="$1" stage="$2" publish_stage="$3"
  [[ -z "$publish_stage" ]] || rm -rf "$publish_stage"
  if [[ "$rc" == 0 ]]; then
    rm -rf "$stage"
  else
    echo "error: collection failed (exit $rc); its staging directory is retained for diagnosis: $stage" >&2
  fi
}

pipeline_self_test() {
  local checks=0 failing statuses rc
  check_pipeline_statuses self-test 0 0 0
  checks=$((checks + 1))
  for failing in 0 1 2; do
    statuses=(0 0 0)
    statuses[failing]=17
    if check_pipeline_statuses self-test "${statuses[@]}" >/dev/null 2>&1; then
      echo "FAIL  pipeline stage $failing was ignored" >&2
      return 1
    else
      rc=$?
    fi
    if [[ "$rc" != 17 ]]; then
      echo "FAIL  pipeline stage $failing returned $rc, want 17" >&2
      return 1
    fi
    checks=$((checks + 1))
  done
  echo "run-baselines pipeline self-test: $checks checks, OK"
}

knob_self_test() {
  local checks=0 normalized
  normalized="$(normalize_knob PROXENOS_BASELINE_SAMPLES 0002 2)"
  [[ "$normalized" == 2 ]]
  checks=$((checks + 1))
  if normalize_knob PROXENOS_BASELINE_SAMPLES 1 2 >/dev/null 2>&1; then
    echo "FAIL  undersized sample knob was accepted" >&2
    return 1
  fi
  checks=$((checks + 1))
  if normalize_knob PROXENOS_BASELINE_BOOTS '3"' 1 >/dev/null 2>&1; then
    echo "FAIL  non-numeric boot knob was accepted" >&2
    return 1
  fi
  checks=$((checks + 1))
  echo "run-baselines knob self-test: $checks checks, OK"
}

runtime_probe_self_test() {
  local runtime="$1" checks=0 fake_dir output
  if js_runtime_version /usr/bin/false >/dev/null 2>&1; then
    echo "FAIL  a failed JavaScript runtime version probe was accepted" >&2
    return 1
  fi
  checks=$((checks + 1))
  fake_dir="$(mktemp -d)"
  printf '#!/bin/sh\nexit 0\n' > "$fake_dir/empty-version"
  chmod +x "$fake_dir/empty-version"
  if js_runtime_version "$fake_dir/empty-version" >/dev/null 2>&1; then
    echo "FAIL  an empty JavaScript runtime version was accepted" >&2
    rm -rf "$fake_dir"
    return 1
  fi
  rm -rf "$fake_dir"
  checks=$((checks + 1))
  output="$(js_runtime_version "$runtime")"
  if ! [[ "$output" == *" (${runtime##*/})" ]]; then
    echo "FAIL  the JavaScript runtime version is not suffixed with the executable: $output" >&2
    return 1
  fi
  checks=$((checks + 1))
  echo "run-baselines runtime probe self-test: $checks checks, OK"
}

tree_identity_self_test() {
  local checks=0 fake_dir before after
  fake_dir="$(mktemp -d)"
  before="$fake_dir/before.json"
  after="$fake_dir/after.json"
  printf '%s\n' '{"head":"same","tree_clean":true,"dirty":[]}' > "$before"
  cp "$before" "$after"
  check_tree_identity_unchanged "$before" "$after"
  checks=$((checks + 1))
  printf '%s\n' '{"head":"different","tree_clean":true,"dirty":[]}' > "$after"
  if check_tree_identity_unchanged "$before" "$after" >/dev/null 2>&1; then
    echo "FAIL  a changed collection tree identity was accepted" >&2
    rm -rf "$fake_dir"
    return 1
  fi
  rm -rf "$fake_dir"
  checks=$((checks + 1))
  echo "run-baselines tree identity self-test: $checks checks, OK"
}

publication_self_test() {
  local checks=0 work stage out prefix shim f names
  names=(a.json b.json g6-local.json c.txt)
  work="$(mktemp -d)"
  stage="$work/stage"
  out="$work/out"
  prefix="$out/M2.3-self"
  mkdir -p "$stage" "$out"
  for f in "${names[@]}" run.json; do
    printf 'new %s\n' "$f" > "$stage/$f"
  done
  printf 'old sidecar\n' > "$prefix-run.json"
  printf 'old leg\n' > "$prefix-a.json"
  (publish_stage=""; publish_evidence "$stage" "$out" "$prefix" "${names[@]}")
  for f in "${names[@]}" run.json; do
    if [[ "$(cat "$prefix-$f")" != "new $f" ]]; then
      echo "FAIL  publication did not install $f" >&2
      rm -rf "$work"
      return 1
    fi
  done
  if [[ -n "$(find "$out" -name '.M2.3-*' -print)" ]]; then
    echo "FAIL  a publication staging directory survived a successful publication" >&2
    rm -rf "$work"
    return 1
  fi
  checks=$((checks + 1))
  # A rename that fails mid-way (a PATH shim `mv` refusing one leg): the old
  # sidecar is already gone and the new one never lands.
  shim="$work/shim"
  mkdir -p "$shim"
  # The shim's `$last`/`$@` are its own, expanded when IT runs.
  # shellcheck disable=SC2016
  printf '#!/bin/sh\nfor last; do :; done\ncase "$last" in *-g6-local.json) exit 1 ;; esac\nexec /bin/mv "$@"\n' > "$shim/mv"
  chmod +x "$shim/mv"
  for f in "${names[@]}" run.json; do
    printf 'newer %s\n' "$f" > "$stage/$f"
  done
  if (publish_stage=""; PATH="$shim:$PATH" publish_evidence "$stage" "$out" "$prefix" "${names[@]}") 2>/dev/null; then
    echo "FAIL  a failing rename was not reported" >&2
    rm -rf "$work"
    return 1
  fi
  if [[ -e "$prefix-run.json" ]]; then
    echo "FAIL  a sidecar was left beside a partial publication" >&2
    rm -rf "$work"
    return 1
  fi
  if [[ "$(cat "$stage/run.json")" != "newer run.json" ]]; then
    echo "FAIL  the collection stage was consumed by a failed publication" >&2
    rm -rf "$work"
    return 1
  fi
  checks=$((checks + 1))
  # The EXIT trap's body: a failed run keeps its stage, a green run removes it;
  # a publication stage never survives either.
  mkdir -p "$work/pub" "$work/stage2"
  finish_collection 1 "$stage" "$work/pub" 2>/dev/null
  if [[ ! -d "$stage" || -d "$work/pub" ]]; then
    echo "FAIL  a failed run did not retain its stage (or kept its publication stage)" >&2
    rm -rf "$work"
    return 1
  fi
  finish_collection 0 "$work/stage2" ""
  if [[ -d "$work/stage2" ]]; then
    echo "FAIL  a green run left its stage behind" >&2
    rm -rf "$work"
    return 1
  fi
  checks=$((checks + 1))
  rm -rf "$work"
  echo "run-baselines publication self-test: $checks checks, OK"
}

if [[ "${1:-}" == "--self-test" ]]; then
  pipeline_self_test
  knob_self_test
  publication_self_test
  self_test_here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
  self_test_runtime="$(command -v node || command -v bun || true)"
  if [[ -z "$self_test_runtime" ]]; then
    echo "error: neither node nor bun on PATH (the sidecar self-test needs one)" >&2
    exit 2
  fi
  runtime_probe_self_test "$self_test_runtime"
  tree_identity_self_test
  "$self_test_runtime" "$self_test_here/write-run-sidecar.mjs" --self-test
  exit 0
fi

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "${here}/../.." && pwd -P)"
cd "$repo_root"

out="${1:-docs/prds/gortyn/results/transcripts}"
mkdir -p "$out"
out="$(cd "$out" && pwd -P)"
host="$(hostname -s)"
prefix="$out/M2.3-$host"

samples="$(normalize_knob PROXENOS_BASELINE_SAMPLES "${PROXENOS_BASELINE_SAMPLES:-30}" 2)"
boots="$(normalize_knob PROXENOS_BASELINE_BOOTS "${PROXENOS_BASELINE_BOOTS:-5}" 1)"
stage="$(mktemp -d)"
publish_stage=""
trap 'finish_collection "$?" "$stage" "$publish_stage"' EXIT
started="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
nextest_log="$stage/baselines-nextest.txt"
probe_log="$stage/probe-self-test.txt"
scanner_log="$stage/scan-self-test.txt"

js_runtime="$(command -v node || command -v bun || true)"
if [[ -z "$js_runtime" ]]; then
  echo "error: neither node nor bun on PATH (the G6 twin and the probe self-test need one)" >&2
  exit 2
fi
tree_identity="$stage/tree-identity.json"
"$js_runtime" "$here/write-run-sidecar.mjs" \
  --capture-tree "$tree_identity" \
  --fallback-head "${PROXENOS_BASELINE_HEAD:-unknown}" \
  --fallback-tree-clean "${PROXENOS_BASELINE_TREE_CLEAN:-unknown}" \
  --fallback-dirty "${PROXENOS_BASELINE_DIRTY:-[]}"

echo "== $host: build proxenos-ssh (the client the e2e legs drive; nextest builds proxd only) =="
cargo build -p proxenos-ssh

echo "== $host: baseline legs at SAMPLES=$samples BOOTS=$boots (evidence -> $stage) =="
# --no-capture: the rigs' `skip:` / `evidence:` lines are stderr of PASSING
# tests, which nextest would otherwise swallow; it also pins one test at a
# time. --no-fail-fast so every leg's output lands in the transcript. The
# perl strips the ANSI colour the two proxd children's tracing writes, so
# the committed transcript is plain text (the M1.1-d transcripts are).
set +e
PROXENOS_BASELINE_SAMPLES="$samples" \
PROXENOS_BASELINE_BOOTS="$boots" \
PROXENOS_SPIKE_EVIDENCE_DIR="$stage" \
PROXENOS_LIVE_SSH_TESTS=1 \
  cargo nextest run -p proxenos-daemon --no-capture --no-fail-fast \
    -E 'test(/grants::spike::g4_sampled|ssh_e2e::baselines::/)' \
    2>&1 | perl -pe 's/\e\[[0-9;]*[A-Za-z]//g' | tee "$nextest_log"
nextest_statuses=("${PIPESTATUS[@]}")
set -e
if check_pipeline_statuses "baseline nextest → ANSI filter → tee" "${nextest_statuses[@]}"; then
  :
else
  pipeline_rc=$?
  echo "error: baseline collection failed — see the transcript above" >&2
  exit "$pipeline_rc"
fi
if grep -n 'skip:' "$nextest_log"; then
  echo "error: a leg self-skipped inside a green run (above) — the collection is incomplete" >&2
  exit 1
fi
summary_line="$(grep -E '^\s*Summary' "$nextest_log" | tail -1 | sed 's/^[[:space:]]*//' || true)"

echo "== $host: rtt-probe.mjs --self-test =="
set +e
"$js_runtime" tools/gortyn-m23/rtt-probe.mjs --self-test 2>&1 | tee "$probe_log"
probe_statuses=("${PIPESTATUS[@]}")
set -e
check_pipeline_statuses "RTT self-test → tee" "${probe_statuses[@]}"

echo "== $host: scan-ssh-exposure.sh --self-test =="
set +e
tools/fleet/scan-ssh-exposure.sh --self-test 2>&1 | tee "$scanner_log"
scanner_statuses=("${PIPESTATUS[@]}")
set -e
check_pipeline_statuses "scanner self-test → tee" "${scanner_statuses[@]}"

echo "== $host: collect =="
# Every leg emits exactly one file; a missing one means a leg ran without
# recording, which is the same failure as a skip.
expected=(
  g5.json
  g4-delivery.json
  g4-run-a-install-wake.json
  g4-run-b-tick-backstop.json
  g6-local.json
  g6-rtt-samples.jsonl
  g6-rtt-phases.jsonl
)
for f in "${expected[@]}"; do
  if [[ ! -s "$stage/$f" ]]; then
    echo "error: leg evidence missing: $stage/$f" >&2
    exit 1
  fi
done

case "$(uname -s)" in
  Darwin) os=macos ;;
  Linux) os=linux ;;
  *) os="$(uname -s)" ;;
esac
# Toolchain provenance, captured THEN checked: a command substitution inside
# an argument list never trips `set -e`, so a missing `rustc` would have
# written `"rustc": ""` into a committed record. One line each — a node
# warning on stderr must not ride into the version string.
kernel_v="$(uname -sr)"
rustc_v="$(rustc -V)"
nextest_v="$(cargo nextest --version | head -n 1)"
ssh_v="$(ssh -V 2>&1 | head -n 1)"
js_v="$(js_runtime_version "$js_runtime")"
: "${kernel_v:?uname -sr printed nothing}" "${rustc_v:?rustc -V printed nothing}" \
  "${nextest_v:?cargo nextest --version printed nothing}" "${ssh_v:?ssh -V printed nothing}" \
  "${js_v:?JavaScript runtime --version printed nothing}"
tree_identity_after="$stage/tree-identity-after.json"
"$js_runtime" "$here/write-run-sidecar.mjs" \
  --capture-tree "$tree_identity_after" \
  --fallback-head "${PROXENOS_BASELINE_HEAD:-unknown}" \
  --fallback-tree-clean "${PROXENOS_BASELINE_TREE_CLEAN:-unknown}" \
  --fallback-dirty "${PROXENOS_BASELINE_DIRTY:-[]}"
check_tree_identity_unchanged "$tree_identity" "$tree_identity_after"
"$js_runtime" "$here/write-run-sidecar.mjs" \
  --out "$stage/run.json" \
  --tree-identity "$tree_identity" \
  --host "$host" \
  --os "$os" \
  --kernel "$kernel_v" \
  --rustc "$rustc_v" \
  --cargo-nextest "$nextest_v" \
  --ssh "$ssh_v" \
  --js-runtime "$js_v" \
  --started "$started" \
  --ended "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
  --samples "$samples" \
  --boots "$boots" \
  --nextest-summary "$summary_line" \
  --evidence-files "${expected[*]}"

# Publish only complete evidence (publish_evidence above). Until this point
# the output directory is untouched, so the end-of-run git capture does not
# see the runner's own transcript writes as a dirty source tree.
publish_evidence "$stage" "$out" "$prefix" "${expected[@]}" baselines-nextest.txt probe-self-test.txt scan-self-test.txt

echo "== collected =="
ls -l "$prefix"-*
