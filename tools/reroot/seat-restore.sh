#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Roll one STOPPED seat back to its kit (the re-root runbook §Rollback).
#
#   tools/reroot/seat-restore.sh --state-dir <dir> --kit <kit dir> [--dry-run]
#
# Every file role the kit recorded goes back to its captured bytes at its
# captured path: config, root-pub, snapshot, the old-root grant set (at its
# recorded set_path, even outside <state_dir>/mesh), host pins, the approval
# enrollment directory and every --ref. A role that was ABSENT at capture
# and exists now is moved aside. Whatever is displaced — the new root's
# files — goes to <kit>/displaced-restore-<ts>/, never deleted.
#
# The voucher: the freshest OLD-root voucher this kit holds goes back — the
# one seat-switch.sh moved aside, else the capture's copy. The new root's
# voucher is moved aside with the rest, so the restarted daemon cannot seat
# itself in the new root's relay slot. If the kit's voucher has expired the
# refresh task mints a fresh one, provided the old root's comp row is
# active (a rollback after retirement started restores comp FIRST).
# Starting the daemon is the operator's, with the service manager's verb.
set -euo pipefail
# shellcheck source=lib.sh source-path=SCRIPTDIR
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"
orig_args=("$@")

state_dir="" kit=""
while [ $# -gt 0 ]; do
  case "$1" in
    --state-dir) state_dir=$2; shift 2 ;;
    --kit) kit=$2; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    *) die "unknown argument $1 (see the header)" ;;
  esac
done
[ -n "$state_dir" ] && [ -n "$kit" ] || die "--state-dir and --kit are required"
[ -f "$kit/MANIFEST.tsv" ] || die "$kit: no MANIFEST.tsv"
# One spelling of the kit path: a trailing slash (tab completion) would make
# the displaced-switch voucher's `find -path` pattern carry `//` and never match.
kit=$(abs_path "$kit")
state_dir=$(cd "$state_dir" && pwd)
[ "$(cat "$kit/state-dir")" = "$state_dir" ] || die "$kit was captured for $(cat "$kit/state-dir"), not $state_dir"
hold_state_lock "$state_dir" "$0" ${orig_args[@]+"${orig_args[@]}"}

# Verify the WHOLE kit before the first write: a missing or damaged kit file
# found halfway would leave the seat with some roles restored and others
# displaced — a mixed old/new state. The captured voucher is not read when
# the switch moved a newer one aside, so it is not required then.
switch_voucher=$(find "$kit" -maxdepth 2 -path "$kit/displaced-switch-*/voucher" | LC_ALL=C sort | tail -1)
while IFS='	' read -r role _ dest digest; do
  [ "$digest" = ABSENT ] && continue
  [ "$role" = voucher ] && [ -n "$switch_voucher" ] && continue
  case "$digest" in
    DIR:*) [ -d "$kit/$dest" ] && [ "DIR:$(tree_sha256 "$kit/$dest")" = "$digest" ] ;;
    *) [ -f "$kit/$dest" ] && [ "$(sha256_of "$kit/$dest")" = "$digest" ] ;;
  esac || die "kit file $kit/$dest ($role) is missing or does not match its captured digest; nothing was restored"
done < "$kit/MANIFEST.tsv"

ts=$(timestamp)
aside=$(fresh_dir "$kit/displaced-restore")
say "seat $state_dir: restoring root $(cat "$kit/old-root.fp") from $kit"
while IFS='	' read -r role live dest digest; do
  if [ "$role" = voucher ] && [ -n "$switch_voucher" ]; then
    displace "$live" "$aside" "$role"
    install_atomic "$switch_voucher" "$live"
    say "  voucher  $live  ← $switch_voucher (the newest old-root voucher)"
    continue
  fi
  if [ "$digest" = ABSENT ]; then
    if [ -e "$live" ]; then
      displace "$live" "$aside" "$role"
      say "  $role  $live  moved aside (absent at capture)"
    fi
    continue
  fi
  case "$digest" in
    DIR:*)
      if [ -d "$live" ] && [ "DIR:$(tree_sha256 "$live")" = "$digest" ]; then
        say "  $role  $live  unchanged"
        continue
      fi
      displace "$live" "$aside" "$role"
      act cp -Rp "$kit/$dest" "$live"
      ;;
    *)
      if [ -f "$live" ] && [ "$(sha256_of "$live")" = "$digest" ]; then
        say "  $role  $live  unchanged"
        continue
      fi
      displace "$live" "$aside" "$role"
      install_atomic "$kit/$dest" "$live"
      ;;
  esac
  say "  $role  $live  restored"
done < "$kit/MANIFEST.tsv"
if [ "$DRY_RUN" = 0 ]; then
  printf '%s\trestore\t%s\n' "$ts" "$(cat "$kit/old-root.fp")" >> "$kit/LOG.tsv"
fi
say "restored; start the seat with its service manager's verb, then verify the old-root paths."
