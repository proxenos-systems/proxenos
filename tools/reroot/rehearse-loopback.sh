#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The re-root's loopback rehearsal (release-readiness R4; the re-root
# runbook §Rehearsal). Everything on 127.0.0.1, in a fresh scratch dir,
# with the rig's OWN processes only (it never touches a selfhost seat: each
# daemon gets a private TMPDIR / XDG_RUNTIME_DIR, so no socket is stolen).
#
#   tools/reroot/rehearse-loopback.sh        # needs a built workspace:
#     cargo build -p proxenos-daemon -p proxenos-agora -p proxenos-test-client
#     cargo build --manifest-path ee/Cargo.toml -p proxenos-entitlementd
#     cargo build --manifest-path spikes/iroh-mesh/Cargo.toml --bin mesh-root --examples
#
# The cast: entitlementd (the real voucher service, a fixture issuer), agora
# (the hosted, entitlement-gated relay + coordinator, booted on root A), and
# three proxd seats. Root A is a `provision` CA; root B is signed from A's
# installed snapshot by the real composer path (`compose-request
# --new-root`) and the fresh-phone stand-in (`provision --from-request`), so
# B re-roots the SAME seat keys under FRESH uuids, as the house will.
#
# What it proves, each step asserted (a failed assertion exits non-zero):
#  - signing: the genesis verifies under B and NOT under A; the identity map
#    joins every member 1:1 on its keys; `--transition` cannot start B;
#  - the identity half (seat 3, holding snapshots): switch A → B with the
#    kit moves `fleet status` to B's epoch 1 and the NEW uuids, the staged
#    host-pin rewrite carries the pinned host key to the new uuid, and the
#    kit's restore brings back A's uuids;
#  - the relay half (seats 1 and 2): `comp add B` BEFORE any seat moves; a
#    switched seat with its voucher cleared opens B's slot FROM ITS VOUCHER
#    while agora's configured slot is still A; a switched seat that KEEPS
#    the old voucher withholds it at its first bind (R4b, future/0215): with
#    the entitlement service unreachable agora denies it `missing voucher`,
#    admits it in neither slot, and the seat removes the withheld voucher;
#    with the old voucher put back, B comp'd and the service reachable, it
#    withholds it again and is admitted in B's slot (the boot refresh minted
#    B's voucher), and the re-planted A voucher leaves its cache (removed or
#    replaced); the kit's restore puts
#    a seat back in A; agora's root + boot-snapshot swap LAST seats the
#    switched seats as members of the boot slot B; removing A's comp row
#    stops A's minting (W3's cutoff check).
# The known limit, from the tree: a plain-HTTP relay can never enter a
# signed relay ceiling (mint requires https), and at installed epoch > 0 an
# empty ceiling is LAN-only, which also keeps the voucher fetch dormant. So
# the relay half runs its seats in the BOOTSTRAP window (no snapshot.bin —
# the rig moves the switched-in snapshot aside, the one step the house never
# takes), and the identity half runs relay-less. Both are stated in the
# transcript. Nothing here is the phone: the simulator suite's ReRootGenesis
# proves the phone half.
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# The kits' helpers (sha256_of, state_lock_free); the rig's own die/ok/step
# below replace lib.sh's output helpers.
# shellcheck source=lib.sh source-path=SCRIPTDIR
. "$REPO/tools/reroot/lib.sh"
KITS="$REPO/tools/reroot"
BIN="$REPO/target/debug"
EE_BIN="$REPO/ee/target/debug"
SPIKE_BIN="$REPO/spikes/iroh-mesh/target/debug"
for b in "$BIN/proxd" "$BIN/proxenos-agora" "$BIN/proxenos-test-client" "$EE_BIN/proxenos-entitlementd" \
  "$SPIKE_BIN/mesh-root" "$SPIKE_BIN/examples/verify_snapshot" "$SPIKE_BIN/examples/dump_members"; do
  [ -x "$b" ] || { echo "missing $b (see the header for the builds)" >&2; exit 2; }
done

W=$(mktemp -d "${TMPDIR:-/tmp}/reroot-rehearsal.XXXXXX")
RUN="$W/run"
mkdir -p "$RUN"
# Each seat's private socket dir (its TMPDIR / XDG_RUNTIME_DIR) lives under a
# SHORT base: a Unix socket path is capped near 104 bytes on macOS, and a
# session scratch path alone can exceed that ("bind IPC listener").
SOCK=$(mktemp -d /tmp/rr-sock.XXXXXX)
echo "rehearsal scratch: $W"
step() { printf '\n== %s\n' "$*"; }
ok() { printf 'OK    %s\n' "$*"; }
die() { printf 'FAIL  %s\n' "$*"; echo "logs: $RUN" >&2; exit 1; }

pids=()
cleanup() {
  for p in ${pids[@]+"${pids[@]}"}; do kill "$p" 2>/dev/null || true; done
  wait 2>/dev/null || true
  # The socket base: each seat removes its sockets on SIGTERM, leaving empty
  # per-seat dirs. rmdir removes only an empty dir, so a socket a seat left
  # behind keeps the base, named here, rather than being deleted unseen.
  for d in "$SOCK"/1 "$SOCK"/2 "$SOCK"/3; do [ ! -d "$d" ] || rmdir "$d" 2>/dev/null || true; done
  rmdir "$SOCK" 2>/dev/null || echo "left behind: $SOCK" >&2
}
trap cleanup EXIT

free_port() { python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
RELAY_PORT=$(free_port)
ENT_PORT=$(free_port)
RELAY="http://127.0.0.1:$RELAY_PORT"
EVENTS="$RUN/agora-events.jsonl"

# wait_for <seconds> <description> <command...>: poll until the command
# succeeds; every wait is bounded.
wait_for() {
  local limit=$1 what=$2 i=0
  shift 2
  until "$@" >/dev/null 2>&1; do
    i=$((i + 1))
    [ "$i" -le $((limit * 2)) ] || die "timed out after ${limit}s waiting for: $what"
    sleep 0.5
  done
  ok "$what"
}
# An agora `allow` for an endpoint into a slot, after a line offset.
allowed_in() { # endpoint, slot hash, from line
  tail -n +"$3" "$EVENTS" 2>/dev/null | jq -e --arg e "$1" --arg s "$2" \
    'select(.event == "allow" and .endpoint_id == $e and .slot == $s)' >/dev/null
}
created_slot() { # slot hash, from line
  tail -n +"$2" "$EVENTS" 2>/dev/null | jq -e --arg s "$1" 'select(.event == "slot_created" and .slot == $s)' >/dev/null
}
filled_slot() { # slot hash, from line
  tail -n +"$2" "$EVENTS" 2>/dev/null | jq -e --arg s "$1" 'select(.event == "slot_filled" and .slot == $s)' >/dev/null
}
entitlement_denied() { # endpoint, reason, from line
  tail -n +"$3" "$EVENTS" 2>/dev/null | jq -e --arg e "$1" --arg d "$2" \
    'select(.event == "entitlement_deny" and .endpoint_id == $e and .detail == $d)' >/dev/null
}
# The first file (the reference) is readable, and the second is absent or
# differs from it: a missing reference is a failure, never a pass.
not_same_file() { [ -r "$1" ] && ! cmp -s "$1" "$2"; }
mark() { if [ -f "$EVENTS" ]; then echo $(($(wc -l < "$EVENTS") + 1)); else echo 1; fi; }
# A seat log's line offset, and a fixed-string match on one line after it.
seat_mark() { if [ -f "$RUN/seat$1.log" ]; then echo $(($(wc -l < "$RUN/seat$1.log") + 1)); else echo 1; fi; }
seat_logged() { # n, from line, message, field
  tail -n +"$2" "$RUN/seat$1.log" 2>/dev/null | grep -F -- "$3" | grep -qF -- "$4"
}

start_seat() { # n
  local s="$W/seat$1"
  TMPDIR="$SOCK/$1" XDG_RUNTIME_DIR="$SOCK/$1" RUST_LOG=info,mesh=debug \
    "$BIN/proxd" --state-dir "$s" >> "$RUN/seat$1.log" 2>&1 &
  eval "SEAT$1_PID=$!"
  pids+=("$!")
}
stop_seat() { # n — the rig's own process, then the state lock must be free
  local pid
  eval "pid=\$SEAT$1_PID"
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  wait_for 20 "seat$1 released its state lock" state_lock_free "$W/seat$1"
}
fleet_status() { TMPDIR="$SOCK/$1" "$BIN/proxenos-test-client" --state-dir "$W/seat$1" fleet status; }
# seat3 at epoch 1 listing a uuid among its members.
seat3_lists() { fleet_status 3 | jq -e --arg u "$1" '.installed_epoch == 1 and ([.members[] | tostring] | any(contains($u)))'; }
agora_alive() { kill -0 "$AGORA_PID"; }

step "1. root A: three seats and agora's coordinator key"
SEAT1=00000000-0000-4000-8000-0073656174a1
SEAT2=00000000-0000-4000-8000-0073656174a2
SEAT3=00000000-0000-4000-8000-0073656174a3
AGORA=00000000-0000-4000-8000-0061676f7261
"$SPIKE_BIN/mesh-root" provision --out "$W/A" --device "$SEAT1" --device "$SEAT2" --device "$SEAT3" --device "$AGORA" > "$RUN/provision-A.log"
HASH_A=$(sha256_of "$W/A/root-pub.sec1")
endpoint() { cat "$W/A/$1.endpoint-id"; }
EP1=$(endpoint "$SEAT1") EP2=$(endpoint "$SEAT2")
ok "root A $(echo "$HASH_A" | cut -c1-16)"

step "2. entitlementd (A comp'd) and agora booted on A"
"$EE_BIN/proxenos-entitlementd" keygen --out "$RUN/issuer.key" --pub-out "$RUN/issuer.pub.sec1" > /dev/null
"$EE_BIN/proxenos-entitlementd" comp --db "$RUN/ent.db" add "$HASH_A" --until never > /dev/null
"$EE_BIN/proxenos-entitlementd" serve --db "$RUN/ent.db" --issuer-key-file "$RUN/issuer.key" \
  --listen "127.0.0.1:$ENT_PORT" > "$RUN/entitlementd.log" 2>&1 &
pids+=("$!")
cp "$W/A/$AGORA.secret" "$RUN/agora.transport.key"
chmod 600 "$RUN/agora.transport.key"
agora_config() { # root dir
  cat > "$RUN/agora.toml" <<EOF
root_pub        = "$1/root-pub.sec1"
boot_snapshot   = "$1/snapshot-1.bin"
verifier_policy = "allow-dev-software"
events_jsonl    = "$EVENTS"

[relay]
http_bind = "127.0.0.1:$RELAY_PORT"

[relay.entitlement]
issuer_pubs = ["$RUN/issuer.pub.sec1"]

[coordinator]
transport_key = "$RUN/agora.transport.key"
relay_urls = ["$RELAY"]
lan_discovery = false
EOF
}
start_agora() {
  RUST_LOG=info "$BIN/proxenos-agora" --config "$RUN/agora.toml" >> "$RUN/agora.log" 2>&1 &
  AGORA_PID=$!
  pids+=("$AGORA_PID")
}
agora_config "$W/A"
start_agora
wait_for 30 "entitlementd answers /healthz" curl -fsS "http://127.0.0.1:$ENT_PORT/healthz"

step "3. seats 1 and 2 (bootstrap window, relay + voucher) and seat 3 (holding A's snapshot)"
for n in 1 2 3; do
  s="$W/seat$n"
  uuid_var="SEAT$n"
  mkdir -p "$s/mesh" "$SOCK/$n"
  chmod 700 "$SOCK/$n"
  cp "$W/A/${!uuid_var}.secret" "$s/mesh/transport.key"
  cp "$W/A/${!uuid_var}.capability.key" "$s/mesh/capability.key"
  cp "$W/A/root-pub.sec1" "$s/mesh/root-pub.sec1"
  chmod 600 "$s/mesh/transport.key" "$s/mesh/capability.key"
done
for n in 1 2; do
  cat > "$W/seat$n/config.toml" <<EOF
[mesh]
relay_urls = ["$RELAY"]
verifier_policy = "allow-dev-software"

[mesh.entitlement]
url = "http://127.0.0.1:$ENT_PORT"
managed_suffixes = ["127.0.0.1"]
refresh_secs = 60
EOF
done
cp "$W/A/snapshot-1.bin" "$W/seat3/mesh/snapshot.bin"
printf '[mesh]\nverifier_policy = "allow-dev-software"\n' > "$W/seat3/config.toml"
mkdir -p "$W/seat3/ssh"
printf '# pinned %s.mesh 2026-10-11T00:00:00Z\n%s.mesh ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIRehearsalPin\n' "$SEAT1" "$SEAT1" > "$W/seat3/ssh/host-pins"
from=$(mark)
start_seat 1
start_seat 2
start_seat 3
wait_for 60 "seat1 admitted to slot A (its voucher's root)" allowed_in "$EP1" "$HASH_A" "$from"
wait_for 60 "seat2 admitted to slot A" allowed_in "$EP2" "$HASH_A" "$from"
wait_for 30 "seat3 reports A's epoch 1 listing its A uuid" seat3_lists "$SEAT3"
fleet_status 3 > "$RUN/seat3-status-A.json"

step "4. signing 1: the genesis under B (the composer's --new-root, the fresh-phone stand-in)"
"$SPIKE_BIN/mesh-root" compose-request --installed "$W/A/snapshot-1.bin" --new-root --lan-only --grants-none \
  --out "$W/genesis.json" > "$RUN/compose.log"
grep -q 'NEW ROOT ONLY' "$RUN/compose.log" || die "no new-root banner"
jq -e '.installed_epoch == 0 and .existing == [] and (.new | length) == 4 and .grants.op == "none"' "$W/genesis.json" > /dev/null ||
  die "the genesis request is not the new-root shape"
ok "genesis request: installed_epoch 0, 4 new, grants none"
"$SPIKE_BIN/mesh-root" provision --out "$W/B" --from-request "$W/genesis.json" > "$RUN/provision-B.log"
HASH_B=$(sha256_of "$W/B/root-pub.sec1")
"$SPIKE_BIN/examples/verify_snapshot" "$W/B/snapshot-1.bin" "$W/B/root-pub.sec1" allow-dev-software > "$RUN/verify-B.json" ||
  die "the genesis does not verify under B"
if "$SPIKE_BIN/examples/verify_snapshot" "$W/B/snapshot-1.bin" "$W/A/root-pub.sec1" allow-dev-software > /dev/null; then
  die "the genesis verifies under A"
fi
ok "genesis verifies under B $(echo "$HASH_B" | cut -c1-16) only"
"$SPIKE_BIN/mesh-root" compose-request --installed "$W/A/snapshot-1.bin" --transition --lan-only --grants-none \
  --out "$W/transition.json" > /dev/null
if "$SPIKE_BIN/mesh-root" provision --out "$W/B-transition" --from-request "$W/transition.json" > "$RUN/transition-refusal.log" 2>&1; then
  die "a fresh root signed the --transition request"
fi
ok "--transition refused at the floor ($(tail -1 "$RUN/transition-refusal.log" | cut -c1-80)…)"
"$SPIKE_BIN/examples/dump_members" "$W/A/snapshot-1.bin" > "$W/dump-A.json"
"$SPIKE_BIN/examples/dump_members" "$W/B/snapshot-1.bin" > "$W/dump-B.json"
"$KITS/identity-map.sh" "$W/dump-A.json" "$W/dump-B.json" > "$W/identity-map.tsv"
[ "$(wc -l < "$W/identity-map.tsv" | tr -d ' ')" = 4 ] || die "identity map is not 4 rows"
NEW1=$(awk -F'\t' -v o="$SEAT1" '$1 == o { print $2 }' "$W/identity-map.tsv")
NEW3=$(awk -F'\t' -v o="$SEAT3" '$1 == o { print $2 }' "$W/identity-map.tsv")
ok "identity map: 4 members joined on keys ($SEAT1 → $NEW1)"

step "5. comp add B on the entitlement box BEFORE any seat moves"
"$EE_BIN/proxenos-entitlementd" comp --db "$RUN/ent.db" add "$HASH_B" --until never > /dev/null
ok "B comp'd"

step "6. the identity half: seat3 switched to B with the kit, then restored"
stop_seat 3
"$KITS/kit-capture.sh" --state-dir "$W/seat3" --kit-root "$W/kits3" > "$RUN/kit3-capture.log"
KIT3=$(find "$W/kits3" -maxdepth 1 -name 'mesh.*')
"$KITS/references.sh" --map "$W/identity-map.tsv" --stage "$W/staged3" "$W/seat3/ssh/host-pins" > "$RUN/kit3-references.log"
"$KITS/seat-switch.sh" --state-dir "$W/seat3" --kit "$KIT3" --root-pub "$W/B/root-pub.sec1" \
  --snapshot "$W/B/snapshot-1.bin" --no-grant-set --staged "$W/staged3" > "$RUN/kit3-switch.log"
grep -q -F "$NEW1.mesh ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIRehearsalPin" "$W/seat3/ssh/host-pins" ||
  die "the pinned host key did not move to seat1's new uuid"
ok "host pin carried to $NEW1.mesh"
start_seat 3
wait_for 30 "seat3 reports B's epoch 1 listing its NEW uuid" seat3_lists "$NEW3"
fleet_status 3 > "$RUN/seat3-status-B.json"
if jq -e --arg u "$SEAT3" '[.members[] | tostring] | any(contains($u))' "$RUN/seat3-status-B.json" > /dev/null; then
  die "seat3 still lists an A uuid under B"
fi
ok "no A uuid under B"
stop_seat 3
"$KITS/seat-restore.sh" --state-dir "$W/seat3" --kit "$KIT3" > "$RUN/kit3-restore.log"
start_seat 3
wait_for 30 "seat3 back on its A uuid after the kit's restore" seat3_lists "$SEAT3"
grep -q -F "$SEAT1.mesh" "$W/seat3/ssh/host-pins" || die "the restore did not bring the old pin back"
ok "old pin restored"

step "7. the relay half: seat1 switched with its voucher CLEARED opens B's slot while agora's configured slot is A"
stop_seat 1
"$KITS/kit-capture.sh" --state-dir "$W/seat1" --kit-root "$W/kits1" > "$RUN/kit1-capture.log"
KIT1=$(find "$W/kits1" -maxdepth 1 -name 'mesh.*')
"$KITS/seat-switch.sh" --state-dir "$W/seat1" --kit "$KIT1" --root-pub "$W/B/root-pub.sec1" \
  --snapshot "$W/B/snapshot-1.bin" --no-grant-set > "$RUN/kit1-switch.log"
[ ! -e "$W/seat1/mesh/voucher.b64" ] || die "the switch left a voucher"
mv "$W/seat1/mesh/snapshot.bin" "$W/seat1/mesh/snapshot.bin.rig-bootstrap" # the loopback concession (header)
from=$(mark)
start_seat 1
wait_for 60 "agora created B's slot from seat1's voucher" created_slot "$HASH_B" "$from"
wait_for 60 "seat1 admitted to slot B" allowed_in "$EP1" "$HASH_B" "$from"
agora_alive || die "agora restarted"
ok "agora's configured slot is still A (the step-2 process, pid $AGORA_PID, never restarted)"

step "8. the forgotten clear: seat2 switched but KEEPING its A voucher"
# The root switch clears the cached voucher (`<state_dir>/mesh/voucher.b64`);
# this step puts the old one back. Agora seats a connection in the slot of
# the voucher's root, so before R4b (future/0215) a seat presenting it with
# the entitlement service unreachable was admitted in A's slot. R4b judges
# the cached voucher at boot against the root the seat pinned and withholds
# another root's (`supervisor.rs`, the R4b comment), and the daemon then
# removes it. 8a asserts that outcome with the entitlement service
# unreachable: the WARN, agora's `missing voucher` deny, admission in
# neither slot, the cache gone. 8b puts the A voucher back again and, with
# B comp'd and the service reachable, asserts in that one boot the WARN
# again, admission in B's slot (the boot refresh mints B's voucher), the A
# voucher gone from the cache, and no admission in A's. The runbook §8.3 /
# §15 step 8 cite this step. Not re-measured here: a proxd without R4b
# (future/0215 holds its pre-R4b measurement). The switch
# still clears the voucher, for those.
stop_seat 2
"$KITS/kit-capture.sh" --state-dir "$W/seat2" --kit-root "$W/kits2" > "$RUN/kit2-capture.log"
KIT2=$(find "$W/kits2" -maxdepth 1 -name 'mesh.*')
"$KITS/seat-switch.sh" --state-dir "$W/seat2" --kit "$KIT2" --root-pub "$W/B/root-pub.sec1" \
  --snapshot "$W/B/snapshot-1.bin" --no-grant-set > "$RUN/kit2-switch.log"
mv "$W/seat2/mesh/snapshot.bin" "$W/seat2/mesh/snapshot.bin.rig-bootstrap"
# A's voucher, as the switch moved it into the kit: resolved once for 8a and
# 8b, and exactly one non-empty file, so neither step plants a wrong or empty one.
A_VOUCHERS2=("$KIT2"/displaced-switch-*/voucher)
{ [ "${#A_VOUCHERS2[@]}" -eq 1 ] && [ -s "${A_VOUCHERS2[0]}" ]; } \
  || die "8: expected exactly one non-empty displaced voucher in $KIT2, found: ${A_VOUCHERS2[*]}"
A_VOUCHER2=${A_VOUCHERS2[0]}
cp "$A_VOUCHER2" "$W/seat2/mesh/voucher.b64" # the forgotten clear
cp "$W/seat2/config.toml" "$RUN/seat2-config.reachable"
sed "s|http://127.0.0.1:$ENT_PORT|http://127.0.0.1:9|" "$RUN/seat2-config.reachable" > "$W/seat2/config.toml"
from=$(mark)
log_from=$(seat_mark 2)
start_seat 2
wait_for 60 "8a: seat2 (root B on disk, A voucher cached) withheld the A voucher at its first bind" \
  seat_logged 2 "$log_from" "the cached relay voucher is not presented at the first bind" '"it names another mesh root"'
wait_for 60 "8a: entitlement service unreachable: agora denied seat2 \`missing voucher\`" entitlement_denied "$EP2" "missing voucher" "$from"
wait_for 30 "8a: seat2 removed the withheld A voucher" test ! -e "$W/seat2/mesh/voucher.b64"
if allowed_in "$EP2" "$HASH_A" "$from"; then die "8a: seat2 was admitted in slot A on the withheld A voucher"; fi
if allowed_in "$EP2" "$HASH_B" "$from"; then die "8a: seat2 reached slot B with no B voucher"; fi
ok "8a: no admission in slot A or slot B after the restart"
stop_seat 2
cp "$RUN/seat2-config.reachable" "$W/seat2/config.toml"
cp "$A_VOUCHER2" "$W/seat2/mesh/voucher.b64" # forgotten again
from=$(mark)
log_from=$(seat_mark 2)
start_seat 2
wait_for 60 "8b: seat2 (A voucher cached again) withheld it at its first bind" \
  seat_logged 2 "$log_from" "the cached relay voucher is not presented at the first bind" '"it names another mesh root"'
wait_for 60 "8b: B comp'd and the service reachable, seat2 (A voucher withheld): admitted in slot B" allowed_in "$EP2" "$HASH_B" "$from"
wait_for 30 "8b: the re-planted A voucher left seat2's cache (removed or replaced)" \
  not_same_file "$A_VOUCHER2" "$W/seat2/mesh/voucher.b64"
if allowed_in "$EP2" "$HASH_A" "$from"; then die "8b: seat2 was admitted in slot A after this restart"; fi
ok "8b: no slot-A admission after the restart"

step "9. rollback: seat1 restored with its kit is seated in A again; then forward again"
stop_seat 1
mv "$W/seat1/mesh/snapshot.bin.rig-bootstrap" "$KIT1/rig-bootstrap-snapshot"
"$KITS/seat-restore.sh" --state-dir "$W/seat1" --kit "$KIT1" > "$RUN/kit1-restore.log"
[ "$(sha256_of "$W/seat1/mesh/root-pub.sec1")" = "$HASH_A" ] || die "restore did not return root A"
from=$(mark)
start_seat 1
wait_for 60 "seat1 (restored) admitted to slot A" allowed_in "$EP1" "$HASH_A" "$from"
stop_seat 1
"$KITS/seat-switch.sh" --state-dir "$W/seat1" --kit "$KIT1" --root-pub "$W/B/root-pub.sec1" \
  --snapshot "$W/B/snapshot-1.bin" --no-grant-set > "$RUN/kit1-switch-2.log"
mv "$W/seat1/mesh/snapshot.bin" "$W/seat1/mesh/snapshot.bin.rig-bootstrap"
from=$(mark)
start_seat 1
wait_for 60 "seat1 forward again into slot B" allowed_in "$EP1" "$HASH_B" "$from"

step "10. the relay swap LAST: agora restarted on B's root and boot snapshot"
kill "$AGORA_PID"
wait "$AGORA_PID" 2>/dev/null || true
agora_config "$W/B"
from=$(mark)
start_agora
wait_for 30 "agora boot-seeded B (slot_filled for B's hash after the restart)" filled_slot "$HASH_B" "$from"
boot_line=$(grep 'boot-seeded slot loaded' "$RUN/agora.log" | tail -1) || die "agora.log has no boot-seeded line after the swap"
printf '      %s\n' "$boot_line"
wait_for 90 "seat1 admitted to the boot slot B" allowed_in "$EP1" "$HASH_B" "$from"
wait_for 90 "seat2 admitted to the boot slot B" allowed_in "$EP2" "$HASH_B" "$from"

step "11. W3's mint cutoff: remove A's comp row; A's voucher request is refused, B's still mints"
"$EE_BIN/proxenos-entitlementd" comp --db "$RUN/ent.db" remove "$HASH_A" > /dev/null
voucher_code() { # root-pub file
  curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$ENT_PORT/v1/voucher" \
    -H 'content-type: application/json' \
    -d "{\"root_pub_sec1\":\"$(xxd -p "$1" | tr -d '\n')\"}"
}
code_a=$(voucher_code "$W/A/root-pub.sec1")
code_b=$(voucher_code "$W/B/root-pub.sec1")
[ "$code_a" != 200 ] || die "A still mints after its comp row was removed"
[ "$code_b" = 200 ] || die "B does not mint ($code_b)"
ok "A → $code_a, B → $code_b"

step "PASS — the rehearsal's claims held; logs and artifacts: $W"
