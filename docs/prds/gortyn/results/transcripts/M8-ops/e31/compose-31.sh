#!/bin/bash
# The shared seq-13 signing (gortyn/7.5 + gortyn/8.5) — compose epoch 30→31, grant seq 12→13.
# DRAFT 2026-10-22 (tab gortyn-8.5): every FILL below must be set from a ruling before a run; the
# script refuses while any is empty. Never run before proxenos-cf's combined-set ruling.
#   seq 13 = the seq-12 records carried byte-identical (minus DROP_IDS) + 7.5's A + B + 8.5's (c) + (d)
#   A    touch-odin-dev-github-finite-1   allowance new (human_in_loop), odin-dev, GitHub, --uses 6
#   B    touch-mac-dev-github-finite-2    allowance new (human_in_loop), mac-dev, a NEW key (ruled (b)), --uses 6
#   (c)  ssh-signing-mac-dev-odin-dev-from-mjolnir-1   STANDING: mac-dev's odin-dev key, requester mjolnir only
#   (d)  ssh-odin-dev-from-mjolnir-1                   ssh-admission on odin-dev, dialer mjolnir
# The epoch bump is inherent: the phone signs last_signed + 1 and re-mints every member cert at 30 d
# (ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift:6-10, :17, :457-462). Keepers: all 5 installed
# members; 0 new; relay ceiling unchanged (fsn1).
set -euo pipefail
E=~/grant-evidence/seq13-ops/ceremony; M=~/.proxenos/selfhost/state/mesh
MR=/Users/dustin/workspace/proxenos/spikes/iroh-mesh/target/debug/mesh-root
MR_SHA=1a7dcf9c5b9e836fc5166329ddf6764260eba1aa2c0b3ebaaed31131c5105de1   # built from main b63e7072 (compose-30's)
SEQ12=~/grant-evidence/8-ops/ceremony/grants-seq12.json   # composed by compose-30.sh ab; installed 2026-10-15
SEQ12_SHA=dd4df0a22fed735586e218e29d057be6b48669a4b434065b1d4e9ea5575576a7   # compose-30.txt:14
SNAP30_SHA=e4d95834dd48a8b36bb3acceb98fcf4e3041338964bed201a69e6a918019f523   # == 8-ops/ceremony/snapshot-30.bin
SET12_SHA=fe619aabcab258361fdf522a0519482789020cf12e8e3f4feebc17ccf19643a2    # == 8-ops/ceremony/grant-set-12.bin
MAC=47a22b92-ecae-4dfc-8e0b-028ea98c47c9; MAC_USER=656beaca-4a21-4808-9da1-ead65b06bdec
ODIN=c41d6486-5f89-4b3e-9e51-357baef8e1da; ODIN_USER=6cf85aeb-3efc-4d99-abde-856d3fdbe4de
MJ=605462cd-ae0f-474f-8e31-a2f4e9b9c8c2
EXP_LONG=1797790465   # 2026-12-20T18:14:25Z, the standing set's expiry
GH=(--dest-hostkey SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU
    --dest-hostkey SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM
    --dest-hostkey SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s)   # github.com ED25519/ECDSA/RSA
# --- FILL from the rulings -------------------------------------------------------------------
FP_A=SHA256:0W4tWCRtHtQS0CLX+SDq9jWSTUmdqCFTCEgmqR41Tuo   # agent-door-scratch-odin-2026-09 (7.5's proposal)
EXP_A=$EXP_LONG   # operator ruled 2026-10-22 (relayed by proxenos-cf)
FP_B=SHA256:GtSwEbzzFUo2hjCvwS15dvhIR5688s2frlTSWR6BIT8   # proxenos-touch-finite-mac-dev-2026-10 (ED25519), from 7.5; re-read in mac-dev's Bitwarden agent 2026-10-22
EXP_B=$EXP_LONG   # operator ruled 2026-10-22 (relayed by proxenos-cf)
DROP_IDS="touch-mac-dev-github-finite-1"   # spent (M6.5); operator ruled 2026-10-22 (relayed by proxenos-cf)
FP_C=SHA256:17bkgg4GkplbXTl5l6mNCaIp5awE7/xjB2DXNPk3vVw   # mac-dev's odin-dev key (ssh-signing-mac-dev-odin-dev-1)
WITH_CD=yes       # Q-C ruled C1 + (i) + 7d (operator, 2026-10-22)
CD_WINDOW=7d      # (c)/(d) window, Q-C: "7d" (counts from N, the compose clock, NOT from L3) or "long" (= $EXP_LONG)
# ----------------------------------------------------------------------------------------------
for v in EXP_A FP_B EXP_B WITH_CD CD_WINDOW; do [ -n "${!v}" ] || { echo "ABORT: $v is not filled (a ruling is pending)"; exit 2; }; done
pinned() { [ "$(shasum -a 256 "$1" | cut -d' ' -f1)" = "$2" ] || { echo "ABORT: $1 is not $2"; exit 3; }; }
pinned "$MR" "$MR_SHA"; pinned "$SEQ12" "$SEQ12_SHA"
pinned "$M/snapshot.bin" "$SNAP30_SHA"; pinned "$M/grant-set.bin" "$SET12_SHA"
test ! -e "$E/request-31.json" || { echo "ABORT: $E/request-31.json exists"; exit 2; }
N=$(date +%s); echo "$N" > "$E/N.txt"
case "$CD_WINDOW" in 7d) EXP_CD=$((N + 604800));; long) EXP_CD=$EXP_LONG;; *) echo "ABORT: CD_WINDOW is $CD_WINDOW" >&2; exit 2;; esac
echo "# (c)/(d) expire at $EXP_CD ($(date -u -r "$EXP_CD" +%FT%TZ))"
echo "# compose e31 / seq 13 — $(date -u +%FT%TZ); N=$N; tools @ main b63e7072 (pinned binary); seq12 manifest sha $SEQ12_SHA"
DROP_JSON=$(printf '%s\n' $DROP_IDS | jq -R . | jq -s -c 'map(select(. != ""))')
jq --argjson d "$DROP_JSON" '.records |= map(select(.grant_id as $g | $d | index($g) | not))' "$SEQ12" > "$E/grants-0.json"
# A, B: `allowance new` (always human_in_loop), the M6.5 finite shape
"$MR" allowance new --grants "$E/grants-0.json" --out "$E/grants-1.json" \
  --id touch-odin-dev-github-finite-1 --seat "$ODIN" --subject-user "$ODIN_USER" \
  --not-before "$N" --expires-at "$EXP_A" --key "$FP_A" --kind userauth --user git "${GH[@]}" \
  --allow-self-requester --uses 6
"$MR" allowance new --grants "$E/grants-1.json" --out "$E/grants-2.json" \
  --id touch-mac-dev-github-finite-2 --seat "$MAC" --subject-user "$MAC_USER" \
  --not-before "$N" --expires-at "$EXP_B" --key "$FP_B" --kind userauth --user git "${GH[@]}" \
  --allow-self-requester --uses 6
# (c) STANDING ssh-signing at mac-dev (not `allowance new`: it always mints human_in_loop; compose-30's (a) shape)
# (d) ssh-admission at odin-dev, dialer mjolnir (compose-30's (b) shape)
jq --arg mac "$MAC" --arg mu "$MAC_USER" --arg odin "$ODIN" --arg ou "$ODIN_USER" --arg mj "$MJ" --arg fp "$FP_C" \
   --argjson nb "$N" --argjson ex "$EXP_CD" \
  '.records += [
     {grant_id: "ssh-signing-mac-dev-odin-dev-from-mjolnir-1", seat_device_uuid: $mac, subject_user: $mu, class: "ssh-signing",
      binding: {allow_self_requester: false, allow_unbound_destination: false, any_destination: false, any_user: false,
        dest_hostkey_fingerprints: ["SHA256:H1ZFye5CqhhExO13YPkjKj5gj7GysOZ+q0INj97/UoE",
          "SHA256:M/348Q+2+RAPBVrfNXgR4DTv4Wlo9FRoFPLOvrRzG7Y", "SHA256:aG5eeFOrVLg4X9Xu26g9QeWV/JDt75nf23QFrcOxCaA"],
        key_fingerprints: [$fp], kinds: ["userauth"], requester_device_uuids: [$mj], sshsig_namespaces: [], users: ["dustin"]},
      not_before_unix: $nb, expires_at_unix: $ex, human_in_loop: false},
     {grant_id: "ssh-odin-dev-from-mjolnir-1", seat_device_uuid: $odin, subject_user: $ou, class: "ssh-admission",
      binding: {dialer_device_uuids: [$mj], target_services: ["ssh"]},
      not_before_unix: $nb, expires_at_unix: $ex, human_in_loop: false}]' "$E/grants-2.json" > "$E/grants-seq13.json"
EX=(); for u in "$MAC" "$ODIN" "$MJ" 23ce9d5d-e370-4b66-94c0-76ee83475710 e1f22cd0-d1a9-400d-96c3-15a3c756f2bf; do EX+=(--existing "$u"); done
"$MR" compose-request --installed "$M/snapshot.bin" "${EX[@]}" \
  --relay 'fsn1=https://fsn1.relay.proxenos.systems|eu-fsn1' \
  --grants "$E/grants-seq13.json" --installed-grants "$M/grant-set.bin" \
  --out "$E/request-31.json"
echo "## hashes"; shasum -a 256 "$E"/grants-*.json "$E/request-31.json"
W='walk(if type == "array" then sort else . end)'
echo "## carried unchanged? (seq-12 records minus DROP_IDS)"
diff <(jq -S -c --argjson d "$DROP_JSON" ".records[] | select(.grant_id as \$g | \$d | index(\$g) | not) | $W" "$SEQ12" | sort) \
     <(jq -S -c --slurpfile o "$SEQ12" ".records[] | $W | select(.grant_id as \$g | \$o[0].records | map(.grant_id) | index(\$g))" "$E/grants-seq13.json" | sort) \
  && echo "carried: identical ($(jq --argjson d "$DROP_JSON" '[.records[] | select(.grant_id as $g | $d | index($g) | not)] | length' "$SEQ12"))"
echo "## dropped by omission"; echo "$DROP_JSON"
echo "## added"; jq -c --slurpfile o "$SEQ12" '.records[] | select(.grant_id as $g | ($o[0].records | map(.grant_id) | index($g)) | not)' "$E/grants-seq13.json"
echo "## request summary"
jq -c '{version, installed_epoch, existing: (.existing|length), new: (.new|length), relays}' "$E/request-31.json"
jq -c '.grants | {op, installed_seq: (.replace.installed_seq // .installed_seq // null), records: ((.replace.records // .records // [])|length)}' "$E/request-31.json"
