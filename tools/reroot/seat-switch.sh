#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Switch one STOPPED seat to the new root (the re-root runbook §Per seat).
#
#   tools/reroot/seat-switch.sh --state-dir <dir> --kit <kit dir>
#       --root-pub <new root-pub.sec1> --snapshot <new snapshot.bin>
#       (--grant-set <new grant-set.bin> | --no-grant-set)
#       [--staged <references.sh stage dir>] [--dry-run]
#
# In order, refusing before the first write if any check fails:
#  1. no proxd holds the state dir (daemon.lock is free);
#  2. the kit is this seat's and still matches it: root-pub, snapshot,
#     grant set and config hash as captured (the voucher is exempt — the
#     refresh task rewrites it);
#  3. the new root differs from the captured one; the snapshot and the
#     grant set each CLAIM --root-pub as their authority (a root-BINDING
#     check of the payload's `authority_key_sec1`, not verification — the
#     runbook's offline §6/§7 and proxd at install check the signatures);
#     and every staged reference target was captured in the kit and is
#     unchanged since capture and since staging;
# then installs the new root-pub, snapshot and grant set at the paths proxd
# resolves (copy beside + rename), CLEARS the cached relay voucher (moved
# into the kit as displaced-switch-<ts>/voucher — a voucher names its root,
# and proxd seeds relay auth from it unverified at boot, so a stale one
# seats the restarted daemon in the OLD root's relay slot), and applies the
# staged reference copies. `--no-grant-set` moves the old-root grant set
# aside instead (a seat between signing 1 and signing 2 — never under `on`).
# Starting the daemon is the operator's, with the service manager's verb.
set -euo pipefail
# shellcheck source=lib.sh source-path=SCRIPTDIR
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib.sh"
orig_args=("$@")

state_dir="" kit="" new_root="" new_snapshot="" new_grants="" no_grants=0 staged=""
while [ $# -gt 0 ]; do
  case "$1" in
    --state-dir) state_dir=$2; shift 2 ;;
    --kit) kit=$2; shift 2 ;;
    --root-pub) new_root=$2; shift 2 ;;
    --snapshot) new_snapshot=$2; shift 2 ;;
    --grant-set) new_grants=$2; shift 2 ;;
    --no-grant-set) no_grants=1; shift ;;
    --staged) staged=$2; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    *) die "unknown argument $1 (see the header)" ;;
  esac
done
[ -n "$state_dir" ] && [ -n "$kit" ] && [ -n "$new_root" ] && [ -n "$new_snapshot" ] ||
  die "--state-dir, --kit, --root-pub and --snapshot are required"
has_grants=0
[ -n "$new_grants" ] && has_grants=1
if [ "$has_grants" = "$no_grants" ]; then
  die "state the grant plane: exactly one of --grant-set <file> or --no-grant-set"
fi
for f in "$new_root" "$new_snapshot" ${new_grants:+"$new_grants"}; do
  [ -f "$f" ] || die "$f: not a file"
done
state_dir=$(cd "$state_dir" && pwd)
resolve_seat_paths "$state_dir"

# 1. stopped, and no grantless window on an enforcing seat: under
#    `[grants] enforce = "on"` a seat with no set refuses every admission.
hold_state_lock "$state_dir" "$0" ${orig_args[@]+"${orig_args[@]}"}
enforce=$(toml_string "$CONFIG" grants enforce)
[ "$enforce" = UNPARSEABLE ] && die "$CONFIG: [grants] enforce is not a plain quoted string; read it by hand"
if [ "$no_grants" = 1 ] && [ "$enforce" = on ]; then
  die "--no-grant-set on a seat with [grants] enforce = \"on\" would leave it with no grants; install the new root's grant set"
fi

# 2. this seat's kit, unchanged since capture.
[ -f "$kit/MANIFEST.tsv" ] || die "$kit: no MANIFEST.tsv (capture with kit-capture.sh)"
kit=$(abs_path "$kit")
[ "$(cat "$kit/state-dir")" = "$state_dir" ] || die "$kit was captured for $(cat "$kit/state-dir"), not $state_dir"
while IFS='	' read -r role live _ digest; do
  case "$role" in config | root-pub | snapshot | grant-set) ;; *) continue ;; esac
  if [ "$digest" = ABSENT ]; then
    [ -e "$live" ] && die "$role $live appeared since capture; re-capture the kit"
  else
    [ -f "$live" ] || die "$role $live vanished since capture"
    [ "$(sha256_of "$live")" = "$digest" ] || die "$role $live changed since capture; re-capture the kit"
  fi
done < "$kit/MANIFEST.tsv"

# 3. a real switch, and only reference targets the kit holds AS THEY ARE
#    NOW: unchanged since capture (else the switch would overwrite bytes no
#    rollback can bring back — a pin written after capture) and since staging.
new_fp=$(root_fp "$new_root")
[ "$new_fp" != "$(cat "$kit/old-root.fp")" ] || die "--root-pub is the root this seat already pins ($new_fp)"
# Root BINDING (not verification — the signatures are checked offline in the
# runbook's §6/§7 and by proxd at install): the snapshot and the grant set
# must each claim --root-pub as their authority, or the seat would pin one
# root beside artifacts of another.
want=$(hex_of "$new_root")
for art in "$new_snapshot" ${new_grants:+"$new_grants"}; do
  claim=$(authority_claim_hex "$art") ||
    die "root-binding check: $art does not decode as a signed snapshot or grant set; nothing was installed"
  [ "${claim% *}" = "$want" ] ||
    die "root-binding check: $art claims root ${claim#* }, --root-pub is $new_fp; nothing was installed"
done
if [ -n "$staged" ]; then
  [ -f "$staged/targets.tsv" ] || die "$staged: no targets.tsv (stage with references.sh)"
  while IFS='	' read -r n target digest; do
    captured=$(awk -F'\t' -v t="$target" '$2 == t { print $4; exit }' "$kit/MANIFEST.tsv")
    [ -n "$captured" ] ||
      die "staged target $target is not in the kit; capture it with --ref so a rollback restores it"
    now=$(sha256_of "$target")
    [ "$now" = "$captured" ] || die "staged target $target changed since capture; re-capture the kit, then re-stage"
    [ "$now" = "$digest" ] || die "staged target $target changed since staging; re-stage"
    [ -f "$staged/$n.staged" ] || die "$staged/$n.staged missing"
  done < "$staged/targets.tsv"
fi

ts=$(timestamp)
aside=$(fresh_dir "$kit/displaced-switch")
say "seat $state_dir: root $(cat "$kit/old-root.fp") → $new_fp"
install_atomic "$new_root" "$ROOT_PUB" 600
install_atomic "$new_snapshot" "$SNAPSHOT" 600
if [ -n "$new_grants" ]; then
  install_atomic "$new_grants" "$GRANT_SET" 600
else
  displace "$GRANT_SET" "$aside" grant-set
fi
displace "$VOUCHER" "$aside" voucher
if [ -n "$staged" ]; then
  while IFS='	' read -r n target _; do
    install_atomic "$staged/$n.staged" "$target"
  done < "$staged/targets.tsv"
fi
if [ "$DRY_RUN" = 0 ]; then
  printf '%s\tswitch\t%s\n' "$ts" "$new_fp" >> "$kit/LOG.tsv"
fi
say "switched; the cached voucher is cleared. Start the seat with its service manager's verb."
