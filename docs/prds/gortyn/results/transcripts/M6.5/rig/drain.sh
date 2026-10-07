#!/bin/bash
# gortyn/6.5 the SIGTERM drain (§4.3; R-D, R-F, R-H, R-I, R-J; FB-Q34/41/45, CX-Q21/26/27).
# Two concurrent touch-flagship launches: A (32 SIGN clients on K_U; --exec-wall-ms 180000) and B
# (8 standing github-2 loops; 360000 in both trials; trial 2 sleeps 120 s after its loops). Both run
# guest-first handshakes and park. The RIG drives the releases from audit observations:
#   go-A (g_A) -> <= 10 queries until g_A + 10 s for 32 served A identities on distinct connections
#   (i_A) -> go-B1 -> B1's github-2 grant.allowed with no SIGN request row for >= 2 s (held) ->
#   go-B-rest -> [the operator's ONE confirmation: a 'y' in confirm.sh] -> the signal at the earliest
#   time in [i_A + 5 s, min(g_A + 20 s, B1's grant + 60 s)], after a pre-send read of B's grant rows.
# The signal IS the producer checkpoint (checkpoint.sh D<trial>). Anything that cannot fit: the attempt
# is unsuccessful, NO signal; asks reach their normal bounds and parked workers their deadlines.
# Precondition (live): the operator has set Bitwarden to ASK PER USE with no outstanding prompt, and
# restores approve-for-session after the trial (successful or not).
#   drain.sh <1|2> [--dry] [--confirm file|auto]
set -euo pipefail
. "$(dirname "$0")/lib.sh"
trial=$1; shift
dry=0; confirm="file"
while [ $# -gt 0 ]; do case "$1" in --dry) dry=1 ;; --confirm) confirm=$2; shift ;; esac; shift; done
pre=""; [ "$dry" = 1 ] && pre="dry-"
n=1; while [ -e "$OPS/drain/${pre}trial$trial-$n" ]; do n=$((n + 1)); done
mkdir -p "$OPS/drain"; X="$OPS/drain/${pre}trial$trial-$n"; mkdir "$X"
exec > >(tee -a "$X/drain.log") 2>&1
echo "$X" > "$OPS/drain/CURRENT.tmp"; mv "$OPS/drain/CURRENT.tmp" "$OPS/drain/CURRENT"
# 2026-10-06 rehearsal defect: CURRENT outlived the trial, so a later y landed in a finished trial dir. Its named end:
trap 'rm -f "$OPS/drain/CURRENT"' EXIT
mono() { perl -MTime::HiRes=clock_gettime,CLOCK_MONOTONIC -e 'printf "%.6f\n", clock_gettime(CLOCK_MONOTONIC)'; }
ev() { echo "[$(utc) $(perl "$RIG/clock.pl")] $*" | tee -a "$X/events.txt"; }
q() { "$TC" --state-dir "$SD" query-audit --since "$1" --limit 10000 ${2:+--kind "$2"}; }
sbx_for() { q "$1" sandbox.created | jq -r --arg w "$2/ws" '[.[] | select(any(.payload.mounts[]?; .host_path == $w)) | .payload.sandbox_id][0] // empty'; }
ev "drain trial $trial (dry=$dry, confirm=$confirm) start; dir $X"
perl "$RIG/clock.pl" > "$X/clock-first.txt"
open=$("$TC" --state-dir "$SD" sandbox list | jq 'length')
[ "$open" = 0 ] || { ev "ABORT: $open sandbox(es) open"; exit 3; }
dpid=$(launchctl print "gui/$(id -u)/$LABEL" | awk '$1=="pid"{print $3; exit}'); ev "daemon pid $dpid"

akey=/workspace/keys/K_U.pub; [ "$dry" = 1 ] && akey=/workspace/keys/fetch.pub
ARM_ENV="AKEY=$akey"; export ARM_ENV
prep_launch "${pre}drain$trial-A" "$RIG/guest/arms.sh"; DA=$D
start_launch "$RID_FLAG" 180000 drain-A; LA=$LPID; SA=$SPID; BA=$BOOKMARK; TA=$T0
ARM_ENV="TRIAL=$trial"; export ARM_ENV
prep_launch "${pre}drain$trial-B" "$RIG/guest/arms.sh"; DB=$D
start_launch "$RID_FLAG" 360000 drain-B; LB=$LPID; SB=$SPID; BB=$BOOKMARK; TB=$T0
ev "launched A $DA (bookmark $BA) and B $DB (bookmark $BB)"
perl "$RIG/handshake-host.pl" "$DA/ws/hs" "$DA/host/handshake.tsv" "$LA" 10 300 & HA=$!
perl "$RIG/handshake-host.pl" "$DB/ws/hs" "$DB/host/handshake.tsv" "$LB" 10 300 & HB=$!
set +e; wait "$HA"; ha=$?; wait "$HB"; hb=$?; set -e
ev "handshakes: A exit=$ha $(grep '^# summary' "$DA/host/handshake.tsv" | cut -c1-140); B exit=$hb $(grep '^# summary' "$DB/host/handshake.tsv" | cut -c1-140)"
outcome=unsuccessful; signal=0
finish_both() {
  for side in A B; do
    if [ "$side" = A ]; then D=$DA LPID=$LA SPID=$SA BOOKMARK=$BA; else D=$DB LPID=$LB SPID=$SB BOOKMARK=$BB; fi
    finish_launch; echo "${pre}drain$trial-$side $D $BOOKMARK ${SANDBOX:-} $LRC" >> "$X/launches.txt"
    echo "${pre}drain$trial-$side $D $BOOKMARK ${SANDBOX:-}" >> "$OPS/launch-index.txt"
  done
  perl "$RIG/clock.pl" > "$X/clock-last.txt"
}
if [ "$ha" != 0 ] || [ "$hb" != 0 ]; then ev "UNSUCCESSFUL: a handshake did not finish — no go, no signal"; finish_both; exit 4; fi
A=$(sbx_for "$BA" "$DA"); B=$(sbx_for "$BA" "$DB"); ev "sandboxes A=$A B=$B"
[ -n "$A" ] && [ -n "$B" ] || { ev "UNSUCCESSFUL: sandbox ids not found"; finish_both; exit 4; }

# go-A, then the bounded pre-trigger poll for 32 served A identities on distinct connections.
read -r gA_w gA < <(perl "$RIG/clock.pl"); perl "$RIG/clock.pl" > "$DA/ws/hs/go-A.tmp"; mv "$DA/ws/hs/go-A.tmp" "$DA/ws/hs/go-A"
ev "go-A written (g_A mono $gA)"
iA=""; for k in 1 2 3 4 5 6 7 8 9 10; do
  sleep 1
  c=$(q "$BA" agent.request | jq --arg s "$A" '[.[] | select(.actor_sandbox == $s and .payload.message_type == 11 and .payload.outcome == "served") | .payload.connection_id] | unique | length')
  now=$(mono); ev "poll $k: A served identities on distinct connections = $c"
  if [ "$c" -ge 32 ]; then iA=$now; break; fi
  perl -e 'exit(($ARGV[0] - $ARGV[1]) > 10 ? 0 : 1)' "$now" "$gA" && break
done
if [ -z "$iA" ]; then ev "UNSUCCESSFUL: 32 A identities not observed by g_A + 10 s — no go-B1, no signal; asks reach their bounds"; finish_both; exit 5; fi
ev "i_A mono $iA (32 identities); go-B1"
perl "$RIG/clock.pl" > "$DB/ws/hs/go-B1.tmp"; mv "$DB/ws/hs/go-B1.tmp" "$DB/ws/hs/go-B1"

# B1 held: its github-2 grant.allowed durable, and no SIGN request row for B for >= 2 s.
held=""; b1grant=""; b1conn=""
for k in $(seq 1 40); do
  sleep 0.5
  rows=$(q "$BB")
  g=$(jq -r --arg s "$B" '[.[] | select(.actor_sandbox == $s and .event_kind == "grant.allowed" and .payload.enforcement_point == "ssh_signing")] | length' <<< "$rows")
  sg=$(jq -r --arg s "$B" '[.[] | select(.actor_sandbox == $s and .event_kind == "agent.request" and .payload.message_type == 13)] | length' <<< "$rows")
  if [ "$g" -ge 1 ] && [ -z "$b1grant" ]; then b1grant=$(mono); b1conn=$(jq -r --arg s "$B" '[.[] | select(.actor_sandbox == $s and .event_kind == "agent.request" and .payload.message_type == 11) | .payload.connection_id] | unique | join(",")' <<< "$rows"); ev "B1 grant.allowed observed; B identities connection(s): $b1conn; SIGN rows $sg"; fi
  if [ -n "$b1grant" ] && [ "$sg" != 0 ]; then ev "B1 NOT held: a SIGN request row exists ($sg)"; break; fi
  if [ -n "$b1grant" ] && perl -e 'exit(($ARGV[0] - $ARGV[1]) >= 2 ? 0 : 1)' "$(mono)" "$b1grant"; then held=yes; ev "B1 held >= 2 s (connection $b1conn)"; break; fi
  perl -e 'exit(($ARGV[0] - $ARGV[1]) > 20 ? 0 : 1)' "$(mono)" "$gA" && { ev "B1 not observed held by g_A + 20 s"; break; }
done
if [ -z "$held" ] && [ "$dry" = 0 ]; then ev "UNSUCCESSFUL: no held B1 — no go-B-rest, no signal; restore Bitwarden approve-for-session"; finish_both; exit 6; fi
[ -z "$held" ] && ev "(dry) continuing without a held B1"
perl "$RIG/clock.pl" > "$DB/ws/hs/go-B-rest.tmp"; mv "$DB/ws/hs/go-B-rest.tmp" "$DB/ws/hs/go-B-rest"; ev "go-B-rest written"
gBr=$(mono)
[ -e "$X/confirm" ] && { mv "$X/confirm" "$X/confirm-early-ignored"; ev "an early confirmation (before go-B-rest) was set aside"; }

# The operator's ONE confirmation (A's sheet + B1's Bitwarden prompt visible), then the trigger.
latest=$(perl -e 'my ($g, $b) = @ARGV; my $l = $g + 20; $l = $b + 60 if $b ne "" && $b + 60 < $l; printf "%.6f", $l' "$gA" "$b1grant")
earliest=$(perl -e 'printf "%.6f", $ARGV[0] + 5' "$iA")
ev "trigger window mono [$earliest, $latest]"
if [ "$confirm" = file ]; then
  ev "OPERATOR: when A's Touch ID sheet AND B1's Bitwarden prompt are both up, press y in the confirm window"
  while [ ! -e "$X/confirm" ]; do
    perl -e 'exit($ARGV[0] > $ARGV[1] ? 0 : 1)' "$(mono)" "$latest" && break
    sleep 0.05
  done
  [ -e "$X/confirm" ] && ev "operator confirmed: $(cat "$X/confirm")" || ev "no operator confirmation inside the window"
fi
now=$(mono)
if perl -e 'exit($ARGV[0] > $ARGV[1] ? 0 : 1)' "$now" "$latest" || { [ "$confirm" = file ] && [ ! -e "$X/confirm" ]; }; then
  ev "UNSUCCESSFUL: past the trigger window or unconfirmed — no signal; asks reach their normal bounds"; finish_both; exit 7
fi
perl -MTime::HiRes=sleep,clock_gettime,CLOCK_MONOTONIC -e 'my $t = shift; my $d = $t - clock_gettime(CLOCK_MONOTONIC); sleep($d) if $d > 0' "$earliest"
q "$BB" grant.allowed > "$X/pre-send-B-grants.json"; ev "pre-send read: $(jq --arg s "$B" '[.[] | select(.actor_sandbox == $s)] | length' "$X/pre-send-B-grants.json") B grant.allowed rows durable"
prev=$(tail -1 "$OPS/checkpoint-index.txt" | awk '{print $2}')
earliestB=$(awk -v f="$prev" '$3 > f {print $3}' "$OPS/launch-index.txt" | sort -n | head -1)
[ -n "$earliestB" ] || earliestB=$BA
[ "$BA" -lt "$earliestB" ] && earliestB=$BA
label="D$trial"; [ "$dry" = 1 ] && label="dry-D$trial-$n"
ev "SIGNAL: checkpoint $label over every launch since fence $prev (earliest bookmark $earliestB)"
set +e; bash "$RIG/checkpoint.sh" "$label" "$earliestB"; crc=$?; set -e
signal=1; ev "checkpoint $label exit=$crc"
finish_both
[ "$crc" = 0 ] && echo "$label $(jq .fence "$OPS/checkpoints/$label/fence/fence.json") $(utc)" >> "$OPS/checkpoint-index.txt"
outcome=$([ "$crc" = 0 ] && echo signalled || echo checkpoint-incomplete)
ev "drain trial $trial done: $outcome; RESTORE Bitwarden approve-for-session now"
