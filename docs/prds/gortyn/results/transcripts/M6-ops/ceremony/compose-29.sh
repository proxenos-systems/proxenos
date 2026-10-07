#!/bin/bash
# gortyn/6.5 ceremony — compose epoch 28→29, grant seq 10→11 (design r5.3 §3). bash: --existing must split.
#   compose-29.sh n            the ONE compose clock read N (refuses if already taken); prints T_6 options
#   compose-29.sh build <T_6>  T_6 = the operator's whole hour (unix) >= N + 4 h; 3 x allowance new + compose-request
# Seq 11 = the 4 seq-10 records carried byte-identical + K_F finite (4 uses) + K_U unlimited + K_X expiring (1 use).
# Keepers (--existing, all 5 installed members): mac-dev, odin-dev, mjolnir, agora, pub. Relay ceiling unchanged (fsn1).
set -euo pipefail
E=~/grant-evidence/6-ops/ceremony; M=~/.proxenos/selfhost/state/mesh
MR=/Users/dustin/workspace/proxenos/.claude/worktrees/gortyn-phase-6/spikes/iroh-mesh/target/debug/mesh-root
MR_SHA=29f800f8614296166ae0762fd4ad4f383c57d9f70c8b3cc45f721aa9225f2db9   # build-tools.txt @106b22ac
SEQ10=~/grant-evidence/personal-trim/grants-seq10.json
SEQ10_SHA=04ab4e6c396e397756618730c7468374f40919589e50787a0496c89d0b2e516f
SNAP28_SHA=5ddd079325af79aee1344015f4d2cf36c3526a3220a90df2405c8f3d5d3eb396
SET10_SHA=db62cb2586f1bd52b4c44f057f3b71ce56ae4f2a4ab3f485b66d02a1bc9b9c12
SEAT=47a22b92-ecae-4dfc-8e0b-028ea98c47c9; SUBJECT=656beaca-4a21-4808-9da1-ead65b06bdec
EXP_LONG=1797790465   # 2026-12-20T18:14:25Z, K_F / K_U (the seq-10 records' expiry)
HK=(--dest-hostkey SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU
    --dest-hostkey SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM
    --dest-hostkey SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s)   # github.com ED25519/ECDSA/RSA, sorted
FP_F=SHA256:LVaTK/Hz2AZ/sa6w5Cxz97MGpYyPNIoTPRdUuIOB12U
FP_U=SHA256:8bDH0KK2lUROXYXr6GKRcNN3hvJFbqqrGCtuiTKJsVY
FP_X=SHA256:bPpsAfqOOqj4lkP/wzsAr287eziEiesrLyoZ6SeDvCc
pinned() { [ "$(shasum -a 256 "$1" | cut -d' ' -f1)" = "$2" ] || { echo "ABORT: $1 is not $2"; exit 3; }; }
pinned "$MR" "$MR_SHA"; pinned "$SEQ10" "$SEQ10_SHA"; pinned "$M/snapshot.bin" "$SNAP28_SHA"; pinned "$M/grant-set.bin" "$SET10_SHA"

case "${1:-}" in
n)
  test ! -e "$E/N.txt" || { echo "ABORT: N already read: $(cat "$E/N.txt")"; exit 2; }
  N=$(date +%s); echo "$N" > "$E/N.txt"
  echo "N=$N ($(date -u -r "$N" +%FT%TZ) / $(date -r "$N" '+%H:%M:%S %Z'))"
  min=$((N + 4 * 3600)); first=$(( (min + 3599) / 3600 * 3600 ))
  echo "T_6 options (whole hours >= N + 4 h):"
  for t in $first $((first + 3600)) $((first + 7200)); do echo "  $t  $(date -u -r "$t" +%FT%TZ)  $(date -r "$t" '+%H:%M %Z')"; done ;;
build)
  N=$(cat "$E/N.txt"); T6=${2:?T_6 (unix) required}
  [ $((T6 % 3600)) = 0 ] || { echo "ABORT: T_6 $T6 is not a whole hour"; exit 2; }
  [ "$T6" -ge $((N + 4 * 3600)) ] || { echo "ABORT: T_6 $T6 < N + 4 h ($((N + 4 * 3600)))"; exit 2; }
  [ $((EXP_LONG - N)) -le $((90 * 86400)) ] || { echo "ABORT: the long window exceeds 90 d"; exit 2; }
  test ! -e "$E/request-29.json"
  echo "$T6" > "$E/T6.txt"
  echo "# compose e29 / seq 11 — $(date -u +%FT%TZ); N=$N T_6=$T6 ($(date -u -r "$T6" +%FT%TZ), $(date -r "$T6" '+%H:%M %Z'))"
  echo "## tools: worktree $(git -C /Users/dustin/workspace/proxenos/.claude/worktrees/gortyn-phase-6 rev-parse HEAD), dirty $(git -C /Users/dustin/workspace/proxenos/.claude/worktrees/gortyn-phase-6 status --porcelain | wc -l | tr -d ' ')"
  "$MR" allowance new --grants "$SEQ10" --out "$E/grants-1.json" \
    --id touch-mac-dev-github-finite-1 --seat "$SEAT" --subject-user "$SUBJECT" \
    --not-before "$N" --expires-at "$EXP_LONG" \
    --key "$FP_F" --kind userauth --user git "${HK[@]}" --allow-self-requester --uses 4
  "$MR" allowance new --grants "$E/grants-1.json" --out "$E/grants-2.json" \
    --id touch-mac-dev-github-unlimited-1 --seat "$SEAT" --subject-user "$SUBJECT" \
    --not-before "$N" --expires-at "$EXP_LONG" \
    --key "$FP_U" --kind userauth --kind sshsig --namespace git --user git "${HK[@]}" --allow-self-requester --unlimited
  "$MR" allowance new --grants "$E/grants-2.json" --out "$E/grants-seq11.json" \
    --id touch-mac-dev-sshsig-expiring-1 --seat "$SEAT" --subject-user "$SUBJECT" \
    --not-before "$N" --expires-at "$T6" \
    --key "$FP_X" --kind sshsig --namespace git --allow-self-requester --uses 1
  EX=()
  for u in 47a22b92-ecae-4dfc-8e0b-028ea98c47c9 c41d6486-5f89-4b3e-9e51-357baef8e1da 605462cd-ae0f-474f-8e31-a2f4e9b9c8c2 \
           23ce9d5d-e370-4b66-94c0-76ee83475710 e1f22cd0-d1a9-400d-96c3-15a3c756f2bf; do EX+=(--existing "$u"); done
  "$MR" compose-request --installed "$M/snapshot.bin" "${EX[@]}" \
    --relay 'fsn1=https://fsn1.relay.proxenos.systems|eu-fsn1' \
    --grants "$E/grants-seq11.json" --installed-grants "$M/grant-set.bin" \
    --out "$E/request-29.json"
  echo "## hashes"; shasum -a 256 "$E"/grants-*.json "$E/request-29.json" "$M/snapshot.bin" "$M/grant-set.bin"
  echo "## carried unchanged? (the 4 seq-10 records; list fields as SETS — allowance new re-sorts lists)"
  diff <(jq -S -c '.records[] | walk(if type == "array" then sort else . end)' "$SEQ10" | sort) <(jq -S -c --slurpfile o "$SEQ10" '.records[] | walk(if type == "array" then sort else . end) | select(.grant_id as $g | $o[0].records | map(.grant_id) | index($g))' "$E/grants-seq11.json" | sort) && echo "carried: identical (4)"
  echo "## the 3 added"; jq -c '.records[] | select(.grant_id | startswith("touch-"))' "$E/grants-seq11.json"
  echo "## request summary"
  jq -c '{version, installed_epoch, existing: (.existing|length), new: (.new|length), relays}' "$E/request-29.json"
  jq -c '.grants | {keys: keys, installed_seq: (.replace.installed_seq // .installed_seq // null), records: ((.replace.records // .records // [])|length)}' "$E/request-29.json" ;;
*) echo "usage: compose-29.sh n | build <T_6 unix>" >&2; exit 2 ;;
esac
