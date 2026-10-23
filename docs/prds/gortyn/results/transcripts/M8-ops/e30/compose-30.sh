#!/bin/bash
# gortyn/phase-8 decision 11 dedicated signing — compose epoch 29→30, grant seq 11→12.
#   compose-30.sh ab   seq 12 = the 6 live seq-11 records carried byte-identical + (a) + (b)
#   compose-30.sh b    seq 12 = the 6 live seq-11 records carried byte-identical + (b) only
# Dropped by omission (one REVOKED row): touch-mac-dev-sshsig-expiring-1 (K_X, expired 2026-10-06).
# Keepers (--existing, all 5 installed members). Relay ceiling unchanged (fsn1).
set -euo pipefail
E=~/grant-evidence/8-ops/ceremony; M=~/.proxenos/selfhost/state/mesh
MR=/Users/dustin/workspace/proxenos/spikes/iroh-mesh/target/debug/mesh-root
MR_SHA=1a7dcf9c5b9e836fc5166329ddf6764260eba1aa2c0b3ebaaed31131c5105de1   # built from main b63e7072
SEQ11=~/grant-evidence/6-ops/ceremony/grants-seq11.json   # == the installed seq-11 set (verified 2026-10-15)
SEQ11_SHA=$(shasum -a 256 "$SEQ11" | cut -d' ' -f1)
SNAP29_SHA=6887ef687981e03bd85c9f0bcf7e2a1dbd1c5d8458fd281a34d77ecfb6f0ca73
SET11_SHA=74c53a8ba7b268dc51c14a4231458f64a88d93010867b59f336738c3d60a3ceb
MAC=47a22b92-ecae-4dfc-8e0b-028ea98c47c9; MJ=605462cd-ae0f-474f-8e31-a2f4e9b9c8c2
MJ_USER=c6bd488e-cae0-498b-a060-69678c3f204c   # MJOLNIR\Dustin, the only users row (read 2026-10-15)
FP_P8=SHA256:d7j0Du43eiRN9B/6z2ziTCPjL3v/rgH5P8jFPuUEOAs   # the phase-8 key (M8.0), listed by mjolnir's agent 2026-10-15
EXP_LONG=1797790465   # 2026-12-20T18:14:25Z, the standing set's expiry
HK=(--dest-hostkey SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU
    --dest-hostkey SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM
    --dest-hostkey SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s)   # github.com ED25519/ECDSA/RSA
pinned() { [ "$(shasum -a 256 "$1" | cut -d' ' -f1)" = "$2" ] || { echo "ABORT: $1 is not $2"; exit 3; }; }
pinned "$MR" "$MR_SHA"; pinned "$M/snapshot.bin" "$SNAP29_SHA"; pinned "$M/grant-set.bin" "$SET11_SHA"
MODE=${1:?usage: compose-30.sh ab|b}; case "$MODE" in ab|b) ;; *) echo "usage: compose-30.sh ab|b" >&2; exit 2;; esac
test ! -e "$E/request-30.json" || { echo "ABORT: $E/request-30.json exists"; exit 2; }
N=$(date +%s); echo "$N" > "$E/N.txt"
echo "# compose e30 / seq 12 ($MODE) — $(date -u +%FT%TZ); N=$N; tools @ $(git -C /Users/dustin/workspace/proxenos rev-parse HEAD); seq11 manifest sha $SEQ11_SHA"
# carry: every live seq-11 record; K_X dropped by omission
jq '.records |= map(select(.grant_id != "touch-mac-dev-sshsig-expiring-1"))' "$SEQ11" > "$E/grants-0.json"
# (b) ssh-admission: target mjolnir, dialer mac-dev (the odin-dev record's shape)
jq --arg mj "$MJ" --arg u "$MJ_USER" --arg mac "$MAC" --argjson nb "$N" --argjson ex "$EXP_LONG" \
  '.records += [{grant_id: "ssh-mjolnir-from-mac-dev-incl-sandboxes-1", seat_device_uuid: $mj, subject_user: $u,
     class: "ssh-admission", binding: {dialer_device_uuids: [$mac], target_services: ["ssh"]},
     not_before_unix: $nb, expires_at_unix: $ex, human_in_loop: false}]' "$E/grants-0.json" > "$E/grants-1.json"
if [ "$MODE" = ab ]; then
  # (a) ssh-signing at mjolnir: STANDING (decision 11; human_in_loop false, no budget — the
  # ssh-signing-mac-dev-github-2 shape), the phase-8 key, peer requester mac-dev, user git, GitHub's host keys.
  # Not `allowance new`: it always mints human_in_loop (aborted-hitl/, 2026-10-15).
  jq --arg mj "$MJ" --arg u "$MJ_USER" --arg mac "$MAC" --arg fp "$FP_P8" --argjson nb "$N" --argjson ex "$EXP_LONG" \
    '.records += [{grant_id: "ssh-signing-mjolnir-github-1", seat_device_uuid: $mj, subject_user: $u, class: "ssh-signing",
       binding: {allow_self_requester: false, allow_unbound_destination: false, any_destination: false, any_user: false,
         dest_hostkey_fingerprints: ["SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU",
           "SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM", "SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s"],
         key_fingerprints: [$fp], kinds: ["userauth"], requester_device_uuids: [$mac], sshsig_namespaces: [], users: ["git"]},
       not_before_unix: $nb, expires_at_unix: $ex, human_in_loop: false}]' "$E/grants-1.json" > "$E/grants-seq12.json"
else
  cp "$E/grants-1.json" "$E/grants-seq12.json"
fi
EX=(); for u in 47a22b92-ecae-4dfc-8e0b-028ea98c47c9 c41d6486-5f89-4b3e-9e51-357baef8e1da 605462cd-ae0f-474f-8e31-a2f4e9b9c8c2 \
                23ce9d5d-e370-4b66-94c0-76ee83475710 e1f22cd0-d1a9-400d-96c3-15a3c756f2bf; do EX+=(--existing "$u"); done
"$MR" compose-request --installed "$M/snapshot.bin" "${EX[@]}" \
  --relay 'fsn1=https://fsn1.relay.proxenos.systems|eu-fsn1' \
  --grants "$E/grants-seq12.json" --installed-grants "$M/grant-set.bin" \
  --out "$E/request-30.json"
echo "## hashes"; shasum -a 256 "$E"/grants-*.json "$E/request-30.json"
echo "## carried unchanged? (6 live seq-11 records)"
W='walk(if type == "array" then sort else . end)'
diff <(jq -S -c ".records[] | select(.grant_id != \"touch-mac-dev-sshsig-expiring-1\") | $W" "$SEQ11" | sort) \
     <(jq -S -c --slurpfile o "$SEQ11" ".records[] | $W | select(.grant_id as \$g | \$o[0].records | map(.grant_id) | index(\$g))" "$E/grants-seq12.json" | sort) && echo "carried: identical (6)"
echo "## added"; jq -c --slurpfile o "$SEQ11" '.records[] | select(.grant_id as $g | ($o[0].records | map(.grant_id) | index($g)) | not)' "$E/grants-seq12.json"
echo "## request summary"
jq -c '{version, installed_epoch, existing: (.existing|length), new: (.new|length), relays}' "$E/request-30.json"
jq -c '.grants | {op, installed_seq: (.replace.installed_seq // .installed_seq // null), records: ((.replace.records // .records // [])|length)}' "$E/request-30.json"
