#!/bin/bash
# gortyn/6.5 one-launch arm driver (§4.1, §4.2): fresh <ws>/<hs>, bookmark, whole-second T0, the
# advisory sampler, the launch (ONE step `sh /workspace/arm.sh <arm>`), a PROVISIONAL capture and
# check. Finalized only at the next checkpoint (D1/D2/F) by `finalize.sh`.
#   run-arm.sh <arm>          arms: pc arm2 arm4 arm7 arm2b arm3 arm5a arm5b arm8 arm9-setup arm9-ro
#                                   arm9-nosetup arm9-shared arm9-claude   (arm6: arm6.sh; drain: drain.sh)
set -euo pipefail
. "$(dirname "$0")/lib.sh"
arm=$1
rid=$RID_FLAG; wall=180000; spec=$arm
case "$arm" in
  arm8) rid=$RID_DENY ;;
  arm2b) spec=arm2 ;;
  arm9-claude) wall=900000; spec=dump
    ARM_ENV="EFFORT=${EFFORT:-medium}
TASK='You are in a git repository on a new branch. Using only git commands through the Bash tool: (1) append the line \"edit one\" to NOTES.md, commit it with message \"edit one\", and push the current branch to origin with: git push origin HEAD. (2) Run: git pull --ff-only origin main. (3) Append the line \"edit two\" to NOTES.md, commit it with message \"edit two\", and push again with: git push origin HEAD. Then reply DONE.'"
    export ARM_ENV ;;
  pc|arm2|arm4|arm7|arm3|arm5a|arm5b|arm9-setup|arm9-ro|arm9-nosetup|arm9-shared) ;;
  rehearse-confirm) ;;   # ruling E: the confirm-window focus rehearsal (not an arm)
  *) echo "unknown arm $arm" >&2; exit 2 ;;
esac
case "$arm" in
  arm2|arm2b) say_op="TOUCH the sheet (screenshot it: recipe touch-flagship #<12 hex>…, github.com)" ;;
  arm4) say_op="do NOT touch: let the sheet time out (30 s)" ;;
  arm7) say_op="press CANCEL on the sheet" ;;
  arm3|arm5a|arm5b|arm8|pc|arm9-ro) say_op="expect NO sheet" ;;
  arm9-setup) say_op="expect 2 sheets (the two pushes): TOUCH each; none for fetches" ;;
  arm9-nosetup) say_op="expect 8 sheets: TOUCH each — 3 arrive back to back for the background fetches (each times out 30 s after ITS enqueue)" ;;
  arm9-shared) say_op="expect 1 sheet: TOUCH it" ;;
  arm9-claude) say_op="TOUCH each sheet; count them (expect one per push)" ;;
  rehearse-confirm) say_op="1 sheet: while it is up, CLICK the confirm.sh window, press y (expect \"no drain running\"), check the sheet is STILL up, then TOUCH it" ;;
esac
label=$arm
if [ "${DRY:-0}" = 1 ]; then
  # Rig dry-run (operator-approved 2026-10-06 ~03:15Z): the same guest code with every git URL on the
  # STANDING github-2 key (pushes are rejected by GitHub as read-only); spends nothing, no sheet.
  case "$arm" in arm9-setup|arm9-shared|arm9-ro) ;; *) echo "dry-run covers arm9-setup|arm9-shared|arm9-ro" >&2; exit 2 ;; esac
  label="dry-$arm"; spec="dry-$arm"; say_op="rig dry-run: no sheet (standing key only)"
  ARM_ENV="URL_U=git@gh-fetch:$REPO.git
URL_SHARED=git@gh-fetch-shared:$REPO.git
SHARED_ALIAS=gh-fetch-shared"; export ARM_ENV
fi
open=$("$TC" --state-dir "$SD" sandbox list | jq 'length')
[ "$open" = 0 ] || { echo "ABORT: $open sandbox(es) open — one launch at a time"; exit 3; }
prep_launch "$label" "$RIG/guest/arms.sh"
if [ "${DRY:-0}" = 1 ]; then
  { printf 'Host gh-fetch-shared\n    HostName github.com\n    User git\n    IdentityFile /workspace/keys/fetch.pub\n    IdentitiesOnly yes\n    ControlMaster auto\n    ControlPath /run/cm-%%C\n    ControlPersist 60\n'; cat "$D/hs/ssh/config"; } > "$D/hs/ssh/config.tmp"
  mv "$D/hs/ssh/config.tmp" "$D/hs/ssh/config"; shasum -a 256 "$D/hs/ssh/config" >> "$D/host/inputs.sha256"
fi
if [ "$arm" = arm8 ]; then
  f="$SD/approval/factors/macos_secure_enclave.json"
  { echo "before $(utc)"; shasum -a 256 "$f"; stat -f 'mtime=%m %Sm' "$f"; } > "$D/host/factor-file.txt"
fi
start_launch "$rid" "$wall" "$arm"
echo "== $arm launched $(utc) dir=$D"
echo "   OPERATOR: $say_op"
finish_launch
if [ "$arm" = arm8 ]; then
  { echo "after $(utc)"; shasum -a 256 "$f"; stat -f 'mtime=%m %Sm' "$f"; } >> "$D/host/factor-file.txt"; cat "$D/host/factor-file.txt"
fi
: > "$D/host/operator-notes.txt"
echo "== $label done: exit=$LRC sandbox=$SANDBOX bookmark=$BOOKMARK T0=$T0"
bun "$RIG/check.mjs" "$D" "$D/host/provisional/rows.json" "$spec" | jq -c '{verdict, sheets_by_rows, logins, notice: .notice, sign_rows, verdict_rows, fails: [.findings[] | select(.ok|not) | .what]}'
echo "$label $D $BOOKMARK $SANDBOX" >> "$OPS/launch-index.txt"
