#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the re-root's old→new seat-uuid map from two VERIFIED snapshots'
# structural dumps (the re-root runbook §Identity map), joined on the keys a
# re-enrollment keeps — never on petnames.
#
#   tools/reroot/identity-map.sh <old dump_members.json> <new dump_members.json>
#
# Prints `old_uuid<TAB>new_uuid<TAB>endpoint_id` per member. Refuses unless
# the join is total and one-to-one: every old LIVE member's endpoint_id
# appears exactly once in the new snapshot WITH the same capability_pubkey,
# and the new snapshot holds no member the old one did not. Old members on
# the old snapshot's revocation list are not carried (the composer leaves
# them out of a new-root genesis) and are reported on stderr, not counted.
# Run verify_snapshot on both files first; dump_members alone does not
# verify a signature.
set -euo pipefail
# shellcheck source=lib.sh source-path=SCRIPTDIR
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"

[ $# = 2 ] || die "usage: identity-map.sh <old dump.json> <new dump.json>"
command -v jq >/dev/null 2>&1 || die "jq is required"

jq -r '.revoked_device_uuids[]? | "revoked in the old snapshot, not carried: \(.)"' "$1" >&2
jq -r -n --slurpfile old "$1" --slurpfile new "$2" '
  def keyed(m): m | map({key: .endpoint_id, value: .}) | from_entries;
  ($old[0].revoked_device_uuids // []) as $rv |
  ($old[0].members | map(select(.device_uuid as $u | $rv | index($u) | not))) as $o |
  ($new[0].members) as $n |
  if ($o | length) != ($n | length) then
    error("member counts differ: old \($o | length), new \($n | length)")
  elif (keyed($n) | length) != ($n | length) or (keyed($o) | length) != ($o | length) then
    error("an endpoint_id appears twice in one snapshot")
  else
    keyed($n) as $nk |
    $o[] |
    . as $m |
    ($nk[$m.endpoint_id] // error("old member \($m.device_uuid) (endpoint \($m.endpoint_id[0:8])…) is not in the new snapshot")) as $x |
    if $x.capability_pubkey != $m.capability_pubkey then
      error("endpoint \($m.endpoint_id[0:8])… changed capability key: not the same seat")
    elif $x.device_uuid == $m.device_uuid then
      error("endpoint \($m.endpoint_id[0:8])… kept uuid \($m.device_uuid): a new root must allocate fresh uuids")
    else
      "\($m.device_uuid)\t\($x.device_uuid)\t\($m.endpoint_id)"
    end
  end
'
