#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Self-test of the re-root kit scripts on a SYNTHETIC seat in a fresh temp
# directory (never a real state dir; no daemon, no network). Each refusal
# is asserted by its message, and the happy path by the bytes it leaves:
#
#   tools/reroot/test-kits.sh            # prints one line per check, exits 0 iff all pass
#
# Needs bash, python3 (the flock probe and decode) and jq (identity-map.sh).
# Runs the same on macOS and Linux; the scratch directory is left for
# inspection.
set -euo pipefail
R="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
T=$(mktemp -d "${TMPDIR:-/tmp}/reroot-kits.XXXXXX")
cd "$T"
T=$(pwd) # one spelling: macOS's TMPDIR ends in `/`, which leaves a `//`
fails=0
pass() { printf 'PASS  %s\n' "$1"; }
fail() { printf 'FAIL  %s\n' "$1"; fails=$((fails + 1)); }
# expect_refusal <name> <message fragment> <command...>
expect_refusal() {
  local name=$1 want=$2 out
  shift 2
  if out=$("$@" 2>&1); then
    fail "$name (exited 0)"
  elif printf '%s' "$out" | grep -q -F -- "$want"; then
    pass "$name"
  else
    fail "$name (wrong refusal: $out)"
  fi
}
check() { # <name> <test...>
  local name=$1
  shift
  if "$@"; then pass "$name"; else fail "$name"; fi
}

OLD_A=00000000-0000-4000-8000-736561742d61
OLD_B=00000000-0000-4000-8000-736561742d62
NEW_A=11111111-1111-4111-8111-111111111111
NEW_B=22222222-2222-4222-8222-222222222222
EP_A=$(printf 'a%.0s' $(seq 64))
EP_B=$(printf 'b%.0s' $(seq 64))

# The synthetic seat: a grant-set override OUTSIDE <state_dir>/mesh, a
# cached voucher, a host pin and an SSH alias naming the old uuid.
mkdir -p seat/mesh seat/ssh seat/approval/factors outside new
printf 'old-root' > seat/mesh/root-pub.sec1
printf 'old-snapshot' > seat/mesh/snapshot.bin
printf 'old-voucher' > seat/mesh/voucher.b64
printf 'SECRET-transport' > seat/mesh/transport.key
printf 'SECRET-capability' > seat/mesh/capability.key
printf 'old-grants' > outside/grants.bin
printf 'enrolled' > seat/approval/factors/u1.json
printf '[mesh]\nverifier_policy = "production"\n\n[grants]\nenforce = "on"\nset_path = "%s/outside/grants.bin"  # off the default\n' "$T" > seat/config.toml
printf '%s.mesh ssh-ed25519 AAAAPIN\n' "$OLD_A" > seat/ssh/host-pins
printf 'Host %s.mesh\n  User op\n' "$OLD_B" > ssh_config
printf 'unrelated\n' > unrelated.conf
: > seat/daemon.lock
# The new root's artifacts are REAL signed fixtures (the mesh-cert
# conformance vectors: one root, its snapshot, its grant set), because the
# switch's root-binding check decodes them.
V="$R/../../crates/proxenos-mesh-cert/tests/vectors"
cp "$V/root-pub.sec1" new/root-pub.sec1
cp "$V/snapshot-v3-1.bin" new/snapshot.bin
cp "$V/grant-set-v1.bin" new/grant-set.bin
# Another root (65 SEC1-shaped bytes) and a grant set claiming it: the
# swapped-root pair the binding check must refuse.
python3 -I -c 'import sys; open(sys.argv[1], "wb").write(b"\x04" + bytes(range(1, 65)))' other-root.sec1
python3 -I -c '
import sys
claim = open(sys.argv[1], "rb").read()
payload = b"\x08\x01\x10\x01\x1a" + bytes([len(claim)]) + claim
open(sys.argv[2], "wb").write(b"\x0a" + bytes([len(payload)]) + payload)' other-root.sec1 other-grants.bin

dump() { # <uuid a> <uuid b> <cap b>
  printf '{"members":[{"device_uuid":"%s","endpoint_id":"%s","capability_pubkey":"c1"},{"device_uuid":"%s","endpoint_id":"%s","capability_pubkey":"%s"}]}\n' \
    "$1" "$EP_A" "$2" "$EP_B" "$3"
}

# Windows PowerShell 5.1 reads a BOM-less script as Windows-1252, where the
# last byte of a UTF-8 em dash is a closing double quote: the .ps1 kit and
# its test must stay pure ASCII.
check "the PowerShell kit and its test are pure ASCII" sh -c "! LC_ALL=C grep -q '[^[:print:][:space:]]' '$R/reroot-kit.ps1' '$R/test-kits.ps1'"

# --- capture
"$R/kit-capture.sh" --state-dir seat --kit-root kits --ref ssh_config >/dev/null
K=$(find kits -maxdepth 1 -name 'mesh.*' | head -1)
old_fp=$(cut -c1-16 <<<"$( (command -v shasum >/dev/null && shasum -a 256 seat/mesh/root-pub.sec1) || sha256sum seat/mesh/root-pub.sec1)")
check "capture names the kit by the old root's fingerprint" test "${K#kits/mesh.}" != "$K" -a "$(cut -d- -f1 <<<"${K#kits/mesh.}")" = "$old_fp"
check "capture resolves the grant set outside state/mesh" grep -q -F "$T/outside/grants.bin" "$K/MANIFEST.tsv"
check "capture copies the voucher" test "$(cat "$K/files/voucher")" = old-voucher
check "capture leaves the private keys out of the kit" sh -c "! grep -r -q SECRET '$K'"
check "capture keeps the rest of state/mesh" test -f "$K/mesh/snapshot.bin"
check "capture records the approval enrollment as a directory" grep -q 'approval-factors.*DIR:' "$K/MANIFEST.tsv"
check "capture left the seat untouched" test "$(cat seat/mesh/voucher.b64)" = old-voucher
expect_refusal "capture refuses a non-seat dir" "not a seat state dir" "$R/kit-capture.sh" --state-dir outside --kit-root kits

# --- identity map
dump "$OLD_A" "$OLD_B" c2 > old.json
dump "$NEW_A" "$NEW_B" c2 > new.json
"$R/identity-map.sh" old.json new.json | cut -f1,2 > map.tsv
check "identity map joins on endpoint id" test "$(cat map.tsv)" = "$OLD_A	$NEW_A
$OLD_B	$NEW_B"
dump "$NEW_A" "$NEW_B" c9 > rekeyed.json
expect_refusal "identity map refuses a changed capability key" "changed capability key" "$R/identity-map.sh" old.json rekeyed.json
dump "$OLD_A" "$NEW_B" c2 > kept.json
expect_refusal "identity map refuses a kept uuid" "must allocate fresh uuids" "$R/identity-map.sh" old.json kept.json
printf '{"members":[{"device_uuid":"%s","endpoint_id":"%s","capability_pubkey":"c1"}]}\n' "$NEW_A" "$EP_A" > short.json
expect_refusal "identity map refuses a dropped member" "member counts differ" "$R/identity-map.sh" old.json short.json
# A member on the old snapshot's revocation list is not carried: the
# new-root genesis leaves it out, and the map must neither count it as a
# mismatch nor map it.
jq --arg u "$OLD_B" '.revoked_device_uuids = [$u]' old.json > old-revoked.json
"$R/identity-map.sh" old-revoked.json short.json > map-revoked.tsv 2> map-revoked.err
check "identity map leaves a revoked member out and maps the rest" test "$(cut -f1,2 map-revoked.tsv)" = "$OLD_A	$NEW_A"
check "identity map reports the revoked member" grep -q -F "not carried: $OLD_B" map-revoked.err

# --- references
# The pin is named with a doubled slash: the kit must still recognise it.
"$R/references.sh" --map map.tsv --stage staged "$T//seat/./ssh/host-pins" ssh_config unrelated.conf > refs.out
check "references find both old uuids" grep -q '2 line(s) name an old uuid; staged 2 file(s)' refs.out
check "references stage the new uuid in the pin" grep -q -F "$NEW_A.mesh ssh-ed25519 AAAAPIN" staged/1.staged
check "references never edit in place" grep -q -F "$OLD_A.mesh" seat/ssh/host-pins
expect_refusal "references refuse an existing stage dir" "exists" "$R/references.sh" --map map.tsv --stage staged ssh_config
# A chained map (a new uuid that is also an old one) would rewrite twice.
printf '%s\t%s\n%s\t%s\n' "$OLD_A" "$NEW_A" "$NEW_A" "$NEW_B" > chained.tsv
expect_refusal "references refuse a map whose old and new sets overlap" "must be disjoint" \
  "$R/references.sh" --map chained.tsv --stage chained-stage ssh_config

# --- switch refusals (each before any write)
switch() { "$R/seat-switch.sh" --state-dir seat --kit "$K" --root-pub new/root-pub.sec1 --snapshot new/snapshot.bin "$@"; }
expect_refusal "switch demands a stated grant plane" "exactly one of --grant-set" switch
python3 -c 'import fcntl,sys,time; f=open(sys.argv[1],"rb"); fcntl.flock(f, fcntl.LOCK_EX); open(sys.argv[2],"w").close(); time.sleep(5)' seat/daemon.lock locked &
holder=$!
while [ ! -e locked ]; do sleep 0.1; done
expect_refusal "switch refuses a held state lock" "held by a running proxd" switch --grant-set new/grant-set.bin
wait "$holder"
expect_refusal "switch refuses the same root" "already pins" "$R/seat-switch.sh" --state-dir seat --kit "$K" --root-pub seat/mesh/root-pub.sec1 --snapshot new/snapshot.bin --grant-set new/grant-set.bin
printf 'Host %s.mesh\n' "$OLD_A" > uncaptured.conf
"$R/references.sh" --map map.tsv --stage uncaptured uncaptured.conf > /dev/null
expect_refusal "switch refuses a staged target the kit lacks" "is not in the kit" switch --grant-set new/grant-set.bin --staged uncaptured
printf 'x' >> outside/grants.bin
expect_refusal "switch refuses a kit older than the seat" "changed since capture" switch --grant-set new/grant-set.bin
cp "$K/files/grant-set" outside/grants.bin
expect_refusal "switch refuses a snapshot of another root" "root-binding check: new/snapshot.bin claims root" \
  "$R/seat-switch.sh" --state-dir seat --kit "$K" --root-pub other-root.sec1 --snapshot new/snapshot.bin --grant-set new/grant-set.bin
expect_refusal "switch refuses a grant set of another root" "root-binding check: other-grants.bin claims root" \
  switch --grant-set other-grants.bin
expect_refusal "switch refuses an artifact that does not decode" "does not decode as a signed snapshot" \
  "$R/seat-switch.sh" --state-dir seat --kit "$K" --root-pub new/root-pub.sec1 --snapshot unrelated.conf --grant-set new/grant-set.bin
expect_refusal "switch refuses --no-grant-set on an enforcing seat" 'enforce = "on"' switch --no-grant-set
# Valid TOML spellings the kits' reader does not parse must refuse, never
# read as "off": a dotted key, an inline table, a quoted key.
mkdir -p oddseat/mesh
i=0
for spelling in 'grants.enforce = "on"' 'grants = { enforce = "on" }' '[grants]
"enforce" = "on"'; do
  i=$((i + 1))
  printf '%s\n' "$spelling" > oddseat/config.toml
  expect_refusal "switch refuses an enforce spelling it cannot read ($i)" "not a plain quoted string" \
    "$R/seat-switch.sh" --state-dir oddseat --kit "$K" --root-pub new/root-pub.sec1 --snapshot new/snapshot.bin --no-grant-set
done
printf '[grants]\n# enforce = "on" is the default elsewhere\nenforce = "off"\n' > oddseat/config.toml
expect_refusal "a commented mention of enforce still reads the real value" "was captured for" \
  "$R/seat-switch.sh" --state-dir oddseat --kit "$K" --root-pub new/root-pub.sec1 --snapshot new/snapshot.bin --no-grant-set
# A pin written after the kit was captured, then staged: the switch must
# refuse, or it overwrites bytes no rollback holds.
printf '%s.mesh ssh-ed25519 AAAANEWER\n' "$OLD_B" >> seat/ssh/host-pins
"$R/references.sh" --map map.tsv --stage drifted seat/ssh/host-pins > /dev/null
expect_refusal "switch refuses a staged target changed since capture" "changed since capture; re-capture the kit, then re-stage" \
  switch --grant-set new/grant-set.bin --staged drifted
cp "$K/files/host-pins" seat/ssh/host-pins
# A python3 that does not run (on a Mac, an unagreed Xcode licence) must
# refuse as itself, never as a held lock or an undecodable artifact. The
# REROOT_STATE_LOCK run is the switch as the lock holder re-execs it.
mkdir -p deadpy
printf '#!/bin/sh\necho "You have not agreed to the Xcode license agreements." >&2\nexit 69\n' > deadpy/python3
chmod +x deadpy/python3
expect_dead_python3() { # <name> <command...>
  local name=$1 out
  shift
  if out=$(PATH="$T/deadpy:$PATH" "$@" 2>&1); then
    fail "$name (exited 0)"
  elif ! printf '%s' "$out" | grep -q -F 'python3 does not run — on a Mac an unagreed Xcode licence does this (sudo xcodebuild -license)'; then
    fail "$name (wrong refusal: $out)"
  elif printf '%s' "$out" | grep -q -e 'held by a running proxd' -e 'does not decode'; then
    fail "$name (also misreported: $out)"
  else
    pass "$name"
  fi
}
expect_dead_python3 "capture refuses a python3 that does not run" "$R/kit-capture.sh" --state-dir seat --kit-root deadpy-kits
expect_dead_python3 "a dry-run switch refuses a python3 that does not run" switch --grant-set new/grant-set.bin --dry-run
expect_dead_python3 "the switch refuses a python3 that does not run" switch --grant-set new/grant-set.bin
expect_dead_python3 "the lock holder's switch refuses a python3 that does not run" \
  env REROOT_STATE_LOCK="$T/seat/daemon.lock" "$R/seat-switch.sh" --state-dir seat --kit "$K" --root-pub new/root-pub.sec1 --snapshot new/snapshot.bin --grant-set new/grant-set.bin
expect_dead_python3 "restore refuses a python3 that does not run" "$R/seat-restore.sh" --state-dir seat --kit "$K"
check "the python3 refusals wrote nothing" test ! -e deadpy-kits
check "no refusal wrote anything" test "$(cat seat/mesh/root-pub.sec1)$(cat seat/mesh/voucher.b64)" = old-rootold-voucher

# --- switch
switch --grant-set new/grant-set.bin --staged staged --dry-run > dry.out
check "dry run writes nothing" test "$(cat seat/mesh/root-pub.sec1)" = old-root
# The state lock must be HELD through every write: a `cp` shim earlier on
# PATH probes daemon.lock (a separate open, so a held flock answers "held")
# before each copy the switch makes.
mkdir -p shim
real_cp=$(command -v cp)
cat > shim/cp <<SHIM
#!/usr/bin/env bash
python3 -I -c 'import fcntl, sys
f = open(sys.argv[1], "rb")
try:
    fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    print("free")
except BlockingIOError:
    print("held")' "$T/seat/daemon.lock" >> "\${PROBES:-$T/lock-probes}"
exec "$real_cp" "\$@"
SHIM
chmod +x shim/cp
# A same-second earlier run's displaced dirs (this second and the next nine):
# the switch must take a fresh name and leave theirs untouched.
for ts in $(python3 -I -c 'import time; t = int(time.time()); print(*(time.strftime("%Y%m%dT%H%M%SZ", time.gmtime(t + i)) for i in range(10)))'); do
  mkdir -p "$K/displaced-switch-$ts-001"
  printf 'sentinel' > "$K/displaced-switch-$ts-001/voucher"
done
PATH="$T/shim:$PATH" switch --grant-set new/grant-set.bin --staged staged > /dev/null
check "the switch held the state lock through every copy" sh -c "test -s lock-probes && ! grep -q free lock-probes"
check "earlier same-second displaced dirs are untouched" test "$(cat "$K"/displaced-switch-*-001/voucher | tr -d '\n' | sed 's/sentinel//g')" = ""
mkdir -p sentinels
for d in "$K"/displaced-switch-*-001; do mv "$d" sentinels/; done
check "switch installs the new root and snapshot" sh -c 'cmp -s seat/mesh/root-pub.sec1 new/root-pub.sec1 && cmp -s seat/mesh/snapshot.bin new/snapshot.bin'
check "switch installs the grant set at its resolved path" cmp -s outside/grants.bin new/grant-set.bin
check "switch clears the cached voucher" test ! -e seat/mesh/voucher.b64
check "switch keeps the cleared voucher in the kit" test "$(cat "$K"/displaced-switch-*/voucher)" = old-voucher
check "switch applies the staged pin" grep -q -F "$NEW_A.mesh" seat/ssh/host-pins
check "switch applies the staged SSH alias" grep -q -F "$NEW_B.mesh" ssh_config
check "switch leaves keys alone" test -d seat/approval/factors

# --- restore (the new root's daemon minted a voucher meanwhile)
printf 'new-voucher' > seat/mesh/voucher.b64
printf 'reenrolled' > seat/approval/factors/u1.json
printf 'x' >> "$K/files/grant-set" # the kit damaged in transit
expect_refusal "restore refuses a damaged kit" "does not match its captured digest" \
  "$R/seat-restore.sh" --state-dir seat --kit "$K"
check "the refused restore wrote nothing" sh -c 'cmp -s seat/mesh/root-pub.sec1 new/root-pub.sec1 && cmp -s outside/grants.bin new/grant-set.bin'
printf 'old-grants' > "$K/files/grant-set"
# A captured voucher that no longer matches (the daemon rewrote it during
# capture) does not block a rollback that takes the switch's newer one.
printf 'torn' > "$K/files/voucher"
# The kit named with a trailing slash (tab completion): the switch's newer
# voucher must still be found, or the torn capture would refuse this.
PROBES="$T/lock-probes-restore" PATH="$T/shim:$PATH" "$R/seat-restore.sh" --state-dir seat --kit "$K/" > /dev/null
check "the restore held the state lock through every copy" sh -c "test -s lock-probes-restore && ! grep -q free lock-probes-restore"
check "restore returns the old root and snapshot" test "$(cat seat/mesh/root-pub.sec1)$(cat seat/mesh/snapshot.bin)" = old-rootold-snapshot
check "restore returns the old grant set at its recorded path" test "$(cat outside/grants.bin)" = old-grants
check "restore returns the old-root voucher" test "$(cat seat/mesh/voucher.b64)" = old-voucher
check "restore returns the old pin and alias" test "$(grep -c -F "$OLD_A.mesh" seat/ssh/host-pins)$(grep -c -F "$OLD_B.mesh" ssh_config)" = 11
check "restore returns the old enrollment" test "$(cat seat/approval/factors/u1.json)" = enrolled
check "restore keeps what it displaced" sh -c "test \"\$(cat '$K'/displaced-restore-*/voucher)\" = new-voucher && cmp -s '$K'/displaced-restore-*/root-pub new/root-pub.sec1"
check "the kit logged both moves" test "$(cut -f2 "$K/LOG.tsv" | tr '\n' ' ')" = "switch restore "

printf '%s check(s) failed; scratch: %s\n' "$fails" "$T"
[ "$fails" = 0 ]
