#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Capture one seat's re-root rollback kit (the re-root runbook,
# docs/prds/release-readiness/reroot-runbook.md §Kits). Copies, never moves:
# the seat keeps running on exactly what it had.
#
#   tools/reroot/kit-capture.sh --state-dir <dir> --kit-root <dir>
#       [--ref <file>]... [--dry-run]
#
# Creates <kit-root>/mesh.<old-root-fingerprint>-<UTC timestamp>/ (0700):
#   mesh/            a copy of <state_dir>/mesh WITHOUT its private keys
#                    (`*.key`: transport.key, capability.key) — reference
#                    only. No switch or restore touches the keys, so a
#                    rollback never needs them, and the seat's secrets stay
#                    where they are (the PRD's data inventory)
#   files/<role>     each file a root switch or rollback touches, at the
#                    path proxd resolves (config overrides included, even
#                    outside <state_dir>/mesh): config, root-pub, snapshot,
#                    grant-set, voucher, host-pins, approval-factors (dir),
#                    and every --ref (an SSH config, a recipe file, any
#                    local file naming a seat uuid)
#   MANIFEST.tsv     role, live path, kit path, sha256 (ABSENT when the
#                    file did not exist; DIR:<tree sha> for a directory)
# A running seat may be captured (the copy is read-only); seat-switch.sh
# re-checks the captured digests, so a kit taken before a change refuses.
set -euo pipefail
# shellcheck source=lib.sh source-path=SCRIPTDIR
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"

state_dir="" kit_root="" refs=()
while [ $# -gt 0 ]; do
  case "$1" in
    --state-dir) state_dir=$2; shift 2 ;;
    --kit-root) kit_root=$2; shift 2 ;;
    --ref) refs+=("$2"); shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    *) die "unknown argument $1 (see the header)" ;;
  esac
done
[ -n "$state_dir" ] && [ -n "$kit_root" ] || die "--state-dir and --kit-root are required"
[ -d "$state_dir/mesh" ] || die "$state_dir/mesh: not a seat state dir"
state_dir=$(cd "$state_dir" && pwd)
resolve_seat_paths "$state_dir"
[ -f "$ROOT_PUB" ] || die "$ROOT_PUB: no pinned root to capture"

fp=$(root_fp "$ROOT_PUB")
kit="$kit_root/mesh.$fp-$(timestamp)"
[ -e "$kit" ] && die "$kit exists"
say "seat $state_dir: root $fp → kit $kit"

act mkdir -p "$kit_root"
act mkdir -m 0700 "$kit"
act mkdir -m 0700 "$kit/files"
act mkdir -m 0700 "$kit/mesh"
(cd "$MESH_DIR" && find . -type f ! -name '*.key') | while IFS= read -r f; do
  act mkdir -p "$kit/mesh/$(dirname "$f")"
  act cp -p "$MESH_DIR/$f" "$kit/mesh/$f"
done

manifest=""
add() { # role, live path
  local role=$1 live=$2 digest dest="files/$1"
  [ -e "$live" ] && live=$(abs_path "$live")
  # The digest is taken from the kit's COPY, not the live file: a running
  # daemon can rewrite a file (the voucher refresh, a first-connect pin)
  # between a read and the copy, and the manifest must describe the bytes
  # the kit actually holds. The switch compares live files to these
  # digests, so a capture that raced a write refuses there (re-capture).
  local held="$kit/$dest"
  [ "$DRY_RUN" = 1 ] && held=$live
  if [ -d "$live" ]; then
    act cp -Rp "$live" "$kit/$dest"
    digest="DIR:$(tree_sha256 "$held")"
  elif [ -f "$live" ]; then
    act cp -p "$live" "$kit/$dest"
    digest=$(sha256_of "$held")
  else
    digest=ABSENT dest=-
  fi
  say "  $role  $live  $digest"
  manifest+="$role	$live	$dest	$digest
"
}
add config "$CONFIG"
add root-pub "$ROOT_PUB"
add snapshot "$SNAPSHOT"
add grant-set "$GRANT_SET"
add voucher "$VOUCHER"
add host-pins "$HOST_PINS"
add approval-factors "$FACTORS"
i=0
for r in ${refs[@]+"${refs[@]}"}; do
  i=$((i + 1))
  [ -f "$r" ] || die "--ref $r: not a file"
  add "ref-$i" "$r"
done

if [ "$DRY_RUN" = 1 ]; then
  printf 'dry-run: write %s/MANIFEST.tsv:\n%s' "$kit" "$manifest"
else
  printf '%s' "$manifest" > "$kit/MANIFEST.tsv"
  printf '%s\n' "$fp" > "$kit/old-root.fp"
  printf '%s\n' "$state_dir" > "$kit/state-dir"
fi
say "kit: $kit"
