#!/bin/bash
# T13h (future/0150) splice batch on mac-dev, mechanical. Patches, filters and expected
# reds were fixed beforehand (.claude/splices-t13h/eb66ce11/BATCH.md). Usage: t13h-batch.sh <rows>
# (~-separated: id patch path spliced_sha filter kind). The rows file's order is the run order.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)"
rows="$1"
ts() { date "+%Y-%m-%dT%H:%M:%S%z $*"; }
applied=""
cleanup() { if [ -n "$applied" ]; then git apply -R "$applied" && ts "trap: reversed $applied"; fi; }
trap cleanup EXIT INT TERM
ts "start head $(git rev-parse HEAD)"
git diff --quiet HEAD -- crates || { ts "crates not clean"; exit 3; }
run_pt() {
  local id="$1" filter="$2" log rid rc
  log=$(mktemp "${TMPDIR:-/tmp}/t13h.XXXXXX")
  panoptest run discriminate --root "$PWD" --print-run-id --param "filter=$filter" >"$log" 2>&1
  rc=$?
  cat "$log"
  rid=$(/usr/bin/grep -E '^run ' "$log" | tail -1 | cut -d' ' -f2)
  if [ -n "$rid" ] && [ -d ".panoptest/runs/$rid" ]; then
    cp -R ".panoptest/runs/$rid" ".claude/runs/t13h-eb66ce11/$rid" && ts "$id copied run $rid"
  fi
  ts "$id panoptest exit=$rc run=$rid filter=$filter"
}
while IFS='~' read -r id patch path spliced filter kind; do
  [ -z "$id" ] && continue
  case "$id" in \#*) continue ;; esac
  if [ "$id" = CONTROL ]; then
    ts "CONTROL ($kind) on the unspliced head"
    run_pt CONTROL "$filter"
    continue
  fi
  ts "$id apply $patch sha256 $(shasum -a 256 "$patch" | cut -c1-64)"
  git apply "$patch" || { ts "$id git apply failed"; exit 4; }
  applied="$patch"
  # A multi-file splice cannot be cmp-ed against one path; its primary file's sha and the reversal check stand in.
  if [ "$kind" != multi ]; then git diff -- "$path" | cmp -s - "$patch" || { ts "$id cmp mismatch (offset?)"; exit 5; }; fi
  got=$(shasum -a 256 "$path" | cut -c1-64)
  [ "$got" = "$spliced" ] || { ts "$id spliced sha $got != $spliced"; exit 6; }
  touch "$path"
  ts "$id spliced sha256 $got"
  run_pt "$id" "$filter"
  if [ "$kind" = nff ]; then
    # Informational, not a proof: the suite's cmd has no way to pass --no-fail-fast.
    cargo nextest run --workspace --no-fail-fast -E 'package(proxenos-daemon) | package(proxenos-endpoint)' > ".claude/runs/t13h-eb66ce11/$id.nff.log" 2>&1
    ts "$id raw no-fail-fast exit=$?"
  fi
  git apply -R "$patch"; applied=""
  [ -z "$(git status --porcelain -- crates Cargo.lock mesh_door_outside.rs)" ] && [ ! -e crates/proxenos-daemon/src/target ] && [ ! -e mesh_door_outside.rs ] || { ts "$id not reversed"; exit 7; }
  touch "$path"
  ts "$id reversed sha256 $(shasum -a 256 "$path" | cut -c1-64)"
done < "$rows"
git diff --quiet HEAD -- crates && ts "crates byte-identical to HEAD" || ts "crates DIFFER from HEAD"
ts end
