#!/bin/bash
# rr-audit-attribution: the mac-dev splice batch (S1-S6 hermetic; A1-A2 live AVF), mechanical.
# Patches, filters and expected reds were fixed beforehand by the independent verifier
# (.claude/splices/BATCH.md). Usage: mac-batch.sh <BATCH-ROWS file> (~-separated: id patch path spliced_sha filter kind).
set -uo pipefail
cd "$(git rev-parse --show-toplevel)"
rows="$1"
ts() { date "+%Y-%m-%dT%H:%M:%S%z $*"; }
applied=""
cleanup() { if [ -n "$applied" ]; then git apply -R "$applied" && ts "trap: reversed $applied"; fi; }
trap cleanup EXIT INT TERM
ts "start head $(git rev-parse --short=8 HEAD)"
[ -z "$(git status --porcelain --untracked-files=no)" ] || { ts "tree not clean"; exit 3; }
sign_sandbox_lib() {
  local filter="$1"
  cargo nextest run --workspace --no-run -E "$filter" >/dev/null 2>&1 || return 1
  local bin
  bin=$(cargo nextest list --workspace --list-type binaries-only --message-format json 2>/dev/null \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["rust-binaries"]["proxenos-sandbox"]["binary-path"])')
  scripts/codesign-proxd-macos.sh "$bin" >/dev/null && ts "signed $(basename "$bin")"
}
run_pt() {
  local id="$1" filter="$2" kind="$3"
  if [ "$kind" = avf ]; then
    sign_sandbox_lib "$filter" || { ts "$id build/sign failed"; return 1; }
    PROXENOS_LIVE_AVF_TESTS=1 panoptest run discriminate --root "$PWD" --print-run-id --param "filter=$filter"
  else
    panoptest run discriminate --root "$PWD" --print-run-id --param "filter=$filter"
  fi
  ts "$id panoptest exit=$?"
}
while IFS='~' read -r id patch path spliced filter kind; do
  [ -z "$id" ] && continue
  case "$id" in \#*) continue ;; esac
  if [ "$id" = CONTROL ]; then
    ts "CONTROL ($kind) on the unspliced head"
    run_pt CONTROL "$filter" "$kind"
    continue
  fi
  ts "$id apply $patch"
  git apply "$patch" || { ts "$id git apply failed"; exit 4; }
  applied="$patch"
  git diff -- "$path" | cmp -s - "$patch" || { ts "$id cmp mismatch (offset?)"; exit 5; }
  got=$(shasum -a 256 "$path" | cut -c1-64)
  [ "$got" = "$spliced" ] || { ts "$id spliced sha $got != $spliced"; exit 6; }
  ts "$id spliced sha256 $got"
  run_pt "$id" "$filter" "$kind"
  git apply -R "$patch"; applied=""
  [ -z "$(git diff -- "$path")" ] || { ts "$id not reversed"; exit 7; }
  ts "$id reversed sha256 $(shasum -a 256 "$path" | cut -c1-64)"
done < "$rows"
ts end
