#!/bin/bash
# gortyn/6.5 arm 6 — an approval that creates no authority (§4.2; R-A, CX-Q24/FB-Q33, FB-Q40).
# The launch starts at T_6 - 90 s with no other launch open. The guest-first handshake must finish
# by T_6 - 12 s with all ten round trips <= 2 s; otherwise `nogo` (a timing-precondition miss,
# SIGNs {}, no spend). L_go = 10 s FIXED: `go` is never written before T_6 - 10 s (bracketed by
# wall/monotonic samples; a late release is recorded, never compensated). The countdown runs from
# T_6, which the operator reads back from the SIGNED artifact's expires_at.
#   arm6.sh <T_6> <signed-artifact-file> [--say]
#   arm6.sh <T_dry> - --dry [--say]     rig dry-run: signs with the fetch key (a server-less refusal)
set -euo pipefail
. "$(dirname "$0")/lib.sh"
T6=$1 art=$2; shift 2
dry=0; say=0
for a in "$@"; do case "$a" in --dry) dry=1 ;; --say) say=1 ;; esac; done
announce() { echo "[$(utc) $(hires)] $*"; if [ "$say" = 1 ]; then say "$*" & fi; }
if [ "$dry" = 0 ]; then
  grep -q -- "$T6" "$art" || { echo "ABORT: $T6 does not occur in $art — read T_6 from the SIGNED expires_at"; exit 2; }
  label=arm6; ARM_ENV=""
else
  label=arm6-dry; ARM_ENV="SIGNKEY=/workspace/keys/fetch.pub"
fi
export ARM_ENV
now=$(date -u +%s)
start_at=$((T6 - 90))
[ "$now" -lt "$start_at" ] || { echo "ABORT: now $now is past T_6 - 90 s ($start_at)"; exit 2; }
open=$("$TC" --state-dir "$SD" sandbox list | jq 'length')
[ "$open" = 0 ] || { echo "ABORT: $open sandbox(es) open — no other launch may hold the sheet permit"; exit 3; }
echo "T_6=$T6 ($(date -u -r "$T6" +%FT%TZ)); launch at $start_at; go no earlier than $((T6 - 10)); TOUCH window plan [T_6+2, T_6+10]"
prep_launch "$label" "$RIG/guest/arms.sh"
{ echo "T6=$T6"; echo "artifact=$art"; [ "$art" != - ] && shasum -a 256 "$art"; echo "dry=$dry"; } > "$D/host/arm6-plan.txt"
perl -MTime::HiRes=time,sleep -e 'my $t = shift; my $d = $t - time; sleep($d) if $d > 0' "$start_at"
start_launch "$RID_FLAG" 180000 arm6
announce "arm 6 launched"
perl "$RIG/handshake-host.pl" "$D/ws/hs" "$D/host/handshake.tsv" "$LPID" 10 150 & HPID=$!
set +e; wait "$HPID"; hrc=$?; set -e
sum=$(grep '^# summary' "$D/host/handshake.tsv" || true)
echo "handshake exit=$hrc: $sum"
done_wall=$(sed -n 's/.*done_wall=\([0-9.]*\).*/\1/p' <<< "$sum")
allok=$(sed -n 's/.*all_rtt_le_2s=\([a-z]*\).*/\1/p' <<< "$sum")
ok=$(perl -e 'my ($d, $t, $a) = @ARGV; print(($a eq "yes" && $d ne "" && $d <= $t - 12) ? 1 : 0)' "${done_wall:-}" "$T6" "${allok:-}")
if [ "$ok" != 1 ]; then
  announce "arm 6 timing precondition missed — no go, no sign"
  perl "$RIG/clock.pl" > "$D/ws/hs/nogo.tmp"; mv "$D/ws/hs/nogo.tmp" "$D/ws/hs/nogo"
  echo "nogo written: done_wall=${done_wall:-none} all_rtt_le_2s=${allok:-none} T_6-12=$((T6 - 12))" | tee -a "$D/host/arm6-plan.txt"
else
  # Release go at T_6 - 10 s exactly, never earlier; bracket the write.
  perl -MTime::HiRes=time,sleep,clock_gettime,CLOCK_MONOTONIC -e '
    my ($t6, $dir, $rec) = @ARGV; my $at = $t6 - 10;
    my $d = $at - time; sleep($d) if $d > 0; while (time < $at) { sleep 0.0005 }
    my ($w0, $m0) = (time, clock_gettime(CLOCK_MONOTONIC));
    open(my $f, ">", "$dir/go.tmp") or die; printf $f "%.6f %.6f\n", $w0, $m0; close $f;
    rename("$dir/go.tmp", "$dir/go") or die;
    my ($w1, $m1) = (time, clock_gettime(CLOCK_MONOTONIC));
    open(my $o, ">>", $rec) or die;
    printf $o "go_release wall=[%.6f,%.6f] mono=[%.6f,%.6f] late_by=%.6f\n", $w0, $w1, $m0, $m1, $w0 - $at;
    close $o;' "$T6" "$D/ws/hs" "$D/host/arm6-plan.txt"
  tail -1 "$D/host/arm6-plan.txt"
  announce "go released; the sheet should be up before expiry"
  perl -MTime::HiRes=time,sleep -e 'my $t = shift; my $d = $t - time; sleep($d) if $d > 0' "$T6"
  announce "expired"
  perl -MTime::HiRes=time,sleep -e 'my $t = shift; my $d = $t - time; sleep($d) if $d > 0' "$((T6 + 2))"
  announce "touch now"
  perl -MTime::HiRes=time,sleep -e 'my $t = shift; my $d = $t - time; sleep($d) if $d > 0' "$((T6 + 10))"
  announce "touch window plan closed"
fi
finish_launch
echo "== $label done: exit=$LRC sandbox=$SANDBOX bookmark=$BOOKMARK T0=$T0"
: > "$D/host/operator-notes.txt"
if [ "$dry" = 0 ]; then spec=arm6; else spec=arm6-dry; fi
bun "$RIG/check.mjs" "$D" "$D/host/provisional/rows.json" "$spec" | jq -c '{verdict, notice: .notice, sign_rows, verdict_rows, fails: [.findings[] | select(.ok|not) | .what]}'
echo "$label $D $BOOKMARK $SANDBOX" >> "$OPS/launch-index.txt"
