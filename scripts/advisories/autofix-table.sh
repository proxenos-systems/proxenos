#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over the advisories lane's frontend-autofix scripts: the signed
# commit path (signed-commit.sh) against a fake `gh`, bun-lock-guard.ts
# against synthetic lockfiles, audit-delta.sh against synthetic audits, and
# bun-lock-age.ts against a file:// fake registry.
# Each row discriminates a failure the lane must not have: an unsigned or
# mis-parented commit reaching the standing branch, a reset that touches the
# branch before the commit is Verified, a stale base committed over, a wide
# lockfile change (the #339/#706 shape: a peer bump dragging @tauri-apps/*)
# passing the guard, a fix that adds an advisory or fixes none opening a PR,
# an empty audit read as clean.
#
# No GitHub and no npm: the fake `gh` answers from canned JSON through the
# script's REAL --jq filters and logs every call. Needs bash, jq, base64 and
# bun (BUN=... overrides; the lane runs it under the .bun-version pin before
# minting the App token). One line per row, PASS/FAIL; exit 1 if any row
# failed.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 1
BUN="${BUN:-bun}"
GUARD="$PWD/scripts/advisories/bun-lock-guard.ts"
COMMIT="$PWD/scripts/advisories/signed-commit.sh"

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
fails=0
row() { # row <name> <command...>: PASS iff the command succeeds
  local name="$1"; shift
  if "$@" >"$T/row.out" 2>&1; then echo "PASS  $name"; else echo "FAIL  $name"; sed 's/^/      /' "$T/row.out"; fails=$((fails + 1)); fi
}

# ---- signed-commit.sh against a fake gh ------------------------------------
cat >"$T/bin/gh" <<'EOF'
#!/usr/bin/env bash
# Logs "METHOD path" per call; answers from FAKE_* canned JSON through the
# caller's own --jq filter (gh prints --jq results raw, as jq -r does).
jqf=""; method=""; input=""; params=0; args=()
while [ $# -gt 0 ]; do
  case "$1" in
    --jq) jqf="$2"; shift 2 ;;
    -X) method="$2"; shift 2 ;;
    --input) input="$2"; params=1; shift 2 ;;
    -f|-F) echo "  $2" >>"$FAKE_LOG.fields"; params=1; shift 2 ;;
    *) args+=("$1"); shift ;;
  esac
done
[ "${args[0]:-}" = api ] || exit 99
path="${args[1]}"
[ -n "$method" ] || { [ "$params" = 1 ] && method=POST || method=GET; }
echo "$method $path" >>"$FAKE_LOG"
case "$method $path" in
  "GET repos/o/r/git/ref/heads/main") body="{\"ref\":\"refs/heads/main\",\"object\":{\"sha\":\"$FAKE_BASE\",\"type\":\"commit\"}}" ;;
  "GET repos/o/r/contents/app/bun.lock?ref=$FAKE_BASE") body="{\"path\":\"app/bun.lock\",\"sha\":\"$FAKE_BASE_BLOB\"}" ;;
  "POST graphql") cp "$input" "$FAKE_PAYLOAD"; body="$FAKE_GRAPHQL" ;;
  "GET repos/o/r/commits/$FAKE_OID") body="$FAKE_COMMIT" ;;
  "GET repos/o/r/git/matching-refs/heads/advisories/bun-autofix") body="$FAKE_REFS" ;;
  "POST repos/o/r/git/refs" | "PATCH repos/o/r/git/refs/heads/advisories/bun-autofix" | \
    "DELETE repos/o/r/git/refs/heads/advisories/bun-autofix-staging-7") body='{}' ;;
  *) echo "fake gh: unexpected call: $method $path" >&2; exit 99 ;;
esac
[ -z "$jqf" ] || printf '%s' "$body" | jq -r "$jqf"
EOF
chmod +x "$T/bin/gh"

BASE=1111111111111111111111111111111111111111
OID=2222222222222222222222222222222222222222
printf '{\n  "lockfileVersion": 1,\n}\n' >"$T/new.lock"
printf 'From the advisories lane.\n\ndevalue 5.9.0 -> 5.9.3\n' >"$T/body.txt"
commit_json() { # verified parent files...
  local v="$1" p="$2"; shift 2
  jq -nc --argjson v "$v" --arg p "$p" --args '{sha: env.FAKE_OID, commit: {verification: {verified: $v, reason: (if $v then "valid" else "unsigned" end)}}, parents: [{sha: $p}], files: [$ARGS.positional[] | {filename: .}]}' "$@"
}
run_commit() { # [FAKE_* overrides...] -> exit status in $T/rc, oid in $T/stdout
  rm -f "$T/log" "$T/log.fields" "$T/payload.json"
  env PATH="$T/bin:$PATH" FAKE_LOG="$T/log" FAKE_PAYLOAD="$T/payload.json" \
    FAKE_BASE="$BASE" FAKE_BASE_BLOB=abc123 FAKE_OID="$OID" \
    FAKE_GRAPHQL="{\"data\":{\"createCommitOnBranch\":{\"commit\":{\"oid\":\"$OID\"}}}}" \
    FAKE_COMMIT="$(FAKE_OID=$OID commit_json true "$BASE" app/bun.lock)" \
    FAKE_REFS='[{"ref":"refs/heads/advisories/bun-autofix"},{"ref":"refs/heads/advisories/bun-autofix-staging-7"}]' \
    GH_TOKEN=fake REPO=o/r BASE_BRANCH=main HEAD_BRANCH=advisories/bun-autofix \
    STAGING_BRANCH=advisories/bun-autofix-staging-7 FILE_PATH=app/bun.lock FILE_SRC="$T/new.lock" \
    EXPECTED_BASE_BLOB=abc123 MSG_HEADLINE="deps(app): bun advisory fixes" MSG_BODY_FILE="$T/body.txt" \
    "$@" bash "$COMMIT" >"$T/stdout" 2>"$T/stderr"
  echo $? >"$T/rc"
}
rc_is() { [ "$(cat "$T/rc")" = "$1" ] || { echo "exit $(cat "$T/rc"), want $1"; cat "$T/stderr"; return 1; }; }
calls_are() { diff <(printf '%s\n' "$@") "$T/log" || { echo "call sequence differs (want < got >)"; return 1; }; }
payload_ok() {
  jq -e --arg b "$BASE" '
    (.query | test("createCommitOnBranch\\(input: \\$input\\)")) and
    .variables.input.branch == {repositoryNameWithOwner: "o/r", branchName: "advisories/bun-autofix-staging-7"} and
    .variables.input.expectedHeadOid == $b and
    .variables.input.message.headline == "deps(app): bun advisory fixes" and
    (.variables.input.message.body | startswith("From the advisories lane.")) and
    (.variables.input.fileChanges.additions | length == 1 and .[0].path == "app/bun.lock") and
    (.variables.input.fileChanges | has("deletions") | not)' "$T/payload.json" >/dev/null \
    || { echo "payload shape wrong:"; cat "$T/payload.json"; return 1; }
  jq -r '.variables.input.fileChanges.additions[0].contents' "$T/payload.json" >"$T/b64"
  grep -Eq '^[A-Za-z0-9+/]+={0,2}$' "$T/b64" || { echo "contents is not single-line RFC 4648 base64"; return 1; }
  base64 -d <"$T/b64" 2>/dev/null | cmp -s - "$T/new.lock" || base64 -D <"$T/b64" | cmp -s - "$T/new.lock" \
    || { echo "contents do not decode to the file"; return 1; }
}
OK_SEQ=("GET repos/o/r/git/ref/heads/main" "GET repos/o/r/contents/app/bun.lock?ref=$BASE"
  "POST repos/o/r/git/refs" "POST graphql" "GET repos/o/r/commits/$OID"
  "GET repos/o/r/git/matching-refs/heads/advisories/bun-autofix")
STAGING_DELETE="DELETE repos/o/r/git/refs/heads/advisories/bun-autofix-staging-7"

c_existing() {
  run_commit && rc_is 0 && [ "$(cat "$T/stdout")" = "$OID" ] && payload_ok &&
    calls_are "${OK_SEQ[@]}" "PATCH repos/o/r/git/refs/heads/advisories/bun-autofix" "$STAGING_DELETE" &&
    grep -qx "  sha=$OID" "$T/log.fields" && grep -qx "  force=true" "$T/log.fields" &&
    grep -qx "  ref=refs/heads/advisories/bun-autofix-staging-7" "$T/log.fields" && grep -qx "  sha=$BASE" "$T/log.fields"
}
c_missing() {
  run_commit FAKE_REFS='[{"ref":"refs/heads/advisories/bun-autofix-staging-7"}]' && rc_is 0 &&
    calls_are "${OK_SEQ[@]}" "POST repos/o/r/git/refs" "$STAGING_DELETE" &&
    grep -qx "  ref=refs/heads/advisories/bun-autofix" "$T/log.fields" && ! grep -q force "$T/log.fields"
}
c_stale() {
  run_commit FAKE_BASE_BLOB=def456 && rc_is 3 &&
    calls_are "GET repos/o/r/git/ref/heads/main" "GET repos/o/r/contents/app/bun.lock?ref=$BASE"
}
c_unsigned() {
  run_commit FAKE_COMMIT="$(FAKE_OID=$OID commit_json false "$BASE" app/bun.lock)" && rc_is 1 &&
    calls_are "${OK_SEQ[@]:0:5}" "$STAGING_DELETE"
}
c_misparented() {
  run_commit FAKE_COMMIT="$(FAKE_OID=$OID commit_json true 3333333333333333333333333333333333333333 app/bun.lock)" &&
    rc_is 1 && calls_are "${OK_SEQ[@]:0:5}" "$STAGING_DELETE"
}
c_extra_file() {
  run_commit FAKE_COMMIT="$(FAKE_OID=$OID commit_json true "$BASE" app/bun.lock app/package.json)" &&
    rc_is 1 && calls_are "${OK_SEQ[@]:0:5}" "$STAGING_DELETE"
}
c_graphql_error() {
  run_commit FAKE_GRAPHQL='{"data":{"createCommitOnBranch":null},"errors":[{"message":"Expected branch to point to x"}]}' &&
    rc_is 1 && calls_are "${OK_SEQ[@]:0:4}" "$STAGING_DELETE"
}
row "commit: standing branch exists -> signed commit on staging, verified, ONE force-move, staging deleted" c_existing
row "commit: standing branch absent (merged + auto-deleted) -> created at the signed commit, no force" c_missing
row "commit: base lockfile moved during the run -> exit 3, no ref touched" c_stale
row "commit: GitHub reports the commit unverified -> standing branch untouched" c_unsigned
row "commit: commit not parented on the base -> standing branch untouched" c_misparented
row "commit: commit touches a second file -> standing branch untouched" c_extra_file
row "commit: createCommitOnBranch errors -> standing branch untouched, staging deleted" c_graphql_error

# ---- bun-lock-guard.ts --------------------------------------------------------
# A bun.lock-shaped fixture: lock <out> <devalue-ver> <dompurify-ver> [extra entry lines...]
lock() {
  local out="$1" dv="$2" dp="$3"; shift 3
  {
    printf '{\n  "lockfileVersion": 1,\n  "configVersion": 1,\n  "workspaces": {\n    "": {\n      "name": "app",\n'
    printf '      "dependencies": {\n        "@tauri-apps/api": "^2.11.0",\n        "@tauri-apps/plugin-dialog": "^2.7.1",\n        "dompurify": "^3.4.13",\n      },\n'
    printf '      "devDependencies": {\n        "svelte": "^5.55.5",\n      },\n    },\n  },\n  "packages": {\n'
    printf '    "@tauri-apps/api": ["@tauri-apps/api@%s", "", {}, "sha512-A=="],\n\n' "${TAURI_API:-2.11.1}"
    printf '    "@tauri-apps/plugin-dialog": ["@tauri-apps/plugin-dialog@2.7.2", "", { "dependencies": { "@tauri-apps/api": "^2.11.0" } }, "sha512-B=="],\n\n'
    printf '    "@types/trusted-types": ["@types/trusted-types@2.0.7", "", {}, "sha512-C=="],\n\n'
    printf '    "devalue": ["devalue@%s", "", {}, "sha512-D%s=="],\n\n' "$dv" "$dv"
    printf '    "dompurify": ["dompurify@%s", "%s", { "optionalDependencies": { "@types/trusted-types": "^2.0.7"%s }%s }, "sha512-E%s=="],\n\n' "$dp" "${DP_REG:-}" "${DP_EXTRA_DEP:-}" "${DP_PEER:-}" "$dp"
    for e in "$@"; do printf '    %s\n\n' "$e"; done
    printf '    "svelte": ["svelte@5.56.8", "", { "dependencies": { "devalue": "^5.8.1" } }, "sha512-F=="],\n  }\n}\n'
  } >"$out"
}
lock "$T/base.lock" 5.9.0 3.4.13
guard() { "$BUN" "$GUARD" "$T/base.lock" "$1" devalue dompurify; }
refuses() { # refuses <expected message> <command...>: the command must fail, saying so
  local want="$1"; shift
  if ! "$@" >"$T/g.out" 2>&1 && grep -q -- "$want" "$T/g.out"; then return 0; fi
  cat "$T/g.out"; return 1
}

g_narrow() { lock "$T/n.lock" 5.9.3 3.4.16 && guard "$T/n.lock" >"$T/g.out" &&
  grep -qx "devalue: devalue@5.9.0 -> devalue@5.9.3" "$T/g.out" && grep -qx "dompurify: dompurify@3.4.13 -> dompurify@3.4.16" "$T/g.out"; }
g_peer_drag() { TAURI_API=2.12.1 DP_PEER=', "peerDependencies": { "@tauri-apps/api": "^2.12.0" }' lock "$T/w.lock" 5.9.3 3.4.16 && refuses "@tauri-apps/api: @tauri-apps/api@2.11.1 -> @tauri-apps/api@2.12.1  \[outside" guard "$T/w.lock"; }
g_closure() { DP_EXTRA_DEP=', "trusted-helper": "^1.0.0"' lock "$T/c.lock" 5.9.3 3.4.16 \
  '"trusted-helper": ["trusted-helper@1.0.0", "", {}, "sha512-G=="],' && guard "$T/c.lock" >"$T/g.out" &&
  grep -qx "trusted-helper: (absent) -> trusted-helper@1.0.0" "$T/g.out"; }
g_workspace() { lock "$T/ws.lock" 5.9.3 3.4.16 && sed -i.bak 's/"dompurify": "\^3.4.13"/"dompurify": "^3.4.16"/' "$T/ws.lock" &&
  refuses 'top-level "workspaces" changed' guard "$T/ws.lock"; }
g_registry() { DP_REG="https://evil.example/dompurify-3.4.16.tgz" lock "$T/r.lock" 5.9.3 3.4.16 && refuses "not a default-registry entry" guard "$T/r.lock"; }
g_nochange() { refuses "no package changed at all" guard "$T/base.lock"; }
row "guard: devalue + dompurify only -> narrow, both listed" g_narrow
row "guard: a peer bump drags @tauri-apps/api 2.11->2.12 (the #339 shape) -> refused, named" g_peer_drag
row "guard: a new dependency of the fixed version -> inside the closure, allowed" g_closure
row "guard: the manifest ranges recorded in workspaces move -> refused" g_workspace
row "guard: a changed entry resolves off the default registry -> refused" g_registry
row "guard: nothing changed -> refused" g_nochange
g_tauri_in_closure() { TAURI_API=2.12.1 lock "$T/t.lock" 5.9.0 3.4.13 &&
  refuses "@tauri-apps/api: @tauri-apps/api@2.11.1 -> @tauri-apps/api@2.12.1  \[@tauri-apps moves with the Rust tauri crates\]" \
    "$BUN" "$GUARD" "$T/base.lock" "$T/t.lock" @tauri-apps/api; }
row "guard: the advisory package itself is @tauri-apps/* -> refused, lockstep with the crates" g_tauri_in_closure

# ---- audit-delta.sh --------------------------------------------------------
DELTA="$PWD/scripts/advisories/audit-delta.sh"
adv() { # adv <pkg> <ghsa>...: one `bun audit --json`-shaped object
  local pkg="$1"; shift
  jq -nc --arg p "$pkg" '{($p): [$ARGS.positional[] | {id: 1, url: ("https://github.com/advisories/" + .), title: ("t " + .), severity: "high", vulnerable_versions: "<1"}]}' --args "$@"
}
merge() { jq -sc 'add' "$@"; }
adv vite GHSA-aaaa-aaaa-aaaa GHSA-bbbb-bbbb-bbbb >"$T/vite.json"
adv @vitest/mocker GHSA-cccc-cccc-cccc >"$T/mocker.json"
adv svelte GHSA-dddd-dddd-dddd >"$T/svelte.json"
merge "$T/vite.json" "$T/mocker.json" >"$T/before.json"
echo '{}' >"$T/clean.json"
delta() { "$DELTA" "$T/before.json" "$1" >"$T/d.out" 2>&1; echo $? >"$T/d.rc"; }
d_rc() { [ "$(cat "$T/d.rc")" = "$1" ] || { echo "exit $(cat "$T/d.rc"), want $1"; cat "$T/d.out"; return 1; }; }
d_partial() { delta "$T/mocker.json" && d_rc 0 &&
  grep -qx "fixed: vite https://github.com/advisories/GHSA-aaaa-aaaa-aaaa t GHSA-aaaa-aaaa-aaaa" "$T/d.out" &&
  grep -qx "remaining: @vitest/mocker https://github.com/advisories/GHSA-cccc-cccc-cccc t GHSA-cccc-cccc-cccc" "$T/d.out"; }
d_full() { delta "$T/clean.json" && d_rc 0 && [ "$(grep -c '^fixed: ' "$T/d.out")" = 3 ] && ! grep -q '^remaining: ' "$T/d.out"; }
d_none() { delta "$T/before.json" && d_rc 3; }
d_new() { merge "$T/mocker.json" "$T/svelte.json" >"$T/new.json" && delta "$T/new.json" && d_rc 4 &&
  grep -q "new: svelte https://github.com/advisories/GHSA-dddd-dddd-dddd" "$T/d.out"; }
d_moved() { adv vite GHSA-cccc-cccc-cccc >"$T/moved.json" && delta "$T/moved.json" && d_rc 4; }
d_empty() { : >"$T/empty.json" && delta "$T/empty.json" && d_rc 2; }
d_garbled() { echo '[1]' >"$T/arr.json" && delta "$T/arr.json" && d_rc 2; }
row "delta: one advisory fixed, a human-required one left -> PR, the rest listed as remaining" d_partial
row "delta: everything fixed -> PR, nothing remaining" d_full
row "delta: nothing fixed -> exit 3, no PR" d_none
row "delta: the fix adds an advisory (while fixing others) -> exit 4, no PR" d_new
row "delta: an advisory on a different package counts as new -> exit 4" d_moved
row "delta: an empty audit file is never read as clean -> exit 2" d_empty
row "delta: a non-object audit output -> exit 2" d_garbled

# ---- bun-lock-age.ts against a file:// fake registry --------------------
AGE="$PWD/scripts/advisories/bun-lock-age.ts"
NOW=1792929600 # 2026-10-26T12:00:00Z
DP_OPT='{"@types/trusted-types":"^2.0.7"}'
mkdir -p "$T/npm"
# release <name> <version> <seconds before NOW> <integrity> [optionalDependencies json]:
# add one version to the fake packument, matching what lock() writes for it.
release() {
  local f="$T/npm/${1//\//%2f}"
  [ -s "$f" ] || echo '{"time":{},"versions":{}}' >"$f"
  jq --arg v "$2" --arg t "$(jq -nr --argjson s "$((NOW - $3))" '$s | todateiso8601')" --arg i "$4" --argjson o "${5:-null}" \
    '.time[$v] = $t | .versions[$v] = ({dist: {integrity: $i}} + (if $o then {optionalDependencies: $o} else {} end))' "$f" >"$f.new" && mv "$f.new" "$f"
}
release devalue 5.9.0 $((400 * 86400)) sha512-D5.9.0==
release devalue 5.9.3 $((10 * 86400)) sha512-D5.9.3==
release devalue 5.9.4 $((1 * 86400)) sha512-D5.9.4==
release dompurify 3.4.13 $((400 * 86400)) sha512-E3.4.13== "$DP_OPT"
release dompurify 3.4.16 3600 sha512-E3.4.16== "$DP_OPT"
release trusted-helper 1.0.0 $((3 * 86400)) sha512-G==
release trusted-helper 1.0.1 $((3 * 86400 - 1)) sha512-G==
age() { NOW_EPOCH="$NOW" NPM_REGISTRY="file://$T/npm" "$BUN" "$AGE" "$T/base.lock" "$@"; }
TH='"trusted-helper": ["trusted-helper@VER", "", {}, "sha512-G=="],'
a_old() { lock "$T/a.lock" 5.9.3 3.4.13 && age "$T/a.lock" >"$T/g.out" &&
  grep -qx "OK    devalue: devalue@5.9.3 — matches the registry; published 10 d ago" "$T/g.out"; }
a_young() { lock "$T/a.lock" 5.9.4 3.4.13 && refuses "FAIL  devalue: devalue@5.9.4 — published 24 h ago, under the 72 h minimum" age "$T/a.lock"; }
a_exempt() { lock "$T/a.lock" 5.9.3 3.4.16 && age "$T/a.lock" dompurify@3.4.16 >"$T/g.out" &&
  grep -q "OK    dompurify: dompurify@3.4.16 — matches the registry; the lowest safe release of a package this fix clears, age-exempt" "$T/g.out"; }
a_other_version() { lock "$T/a.lock" 5.9.3 3.4.16 && refuses "FAIL  dompurify: dompurify@3.4.16 — published 1 h ago" age "$T/a.lock" dompurify@3.4.14; }
a_name_only() { lock "$T/a.lock" 5.9.3 3.4.16 && refuses "FAIL  dompurify: dompurify@3.4.16 — published 1 h ago" age "$T/a.lock" dompurify; }
a_boundary() { lock "$T/a.lock" 5.9.0 3.4.13 "${TH/VER/1.0.0}" && age "$T/a.lock" >"$T/g.out" &&
  grep -qx "OK    trusted-helper: trusted-helper@1.0.0 — matches the registry; published 3 d ago" "$T/g.out"; }
a_boundary_minus() { lock "$T/a.lock" 5.9.0 3.4.13 "${TH/VER/1.0.1}" && refuses "FAIL  trusted-helper: trusted-helper@1.0.1 — published 71 h ago" age "$T/a.lock"; }
a_no_answer() { lock "$T/a.lock" 5.9.0 3.4.13 '"ghost": ["ghost@1.0.0", "", {}, "sha512-H=="],' &&
  refuses "FAIL  ghost: ghost@1.0.0 — no packument" age "$T/a.lock"; }
a_no_version() { lock "$T/a.lock" 5.9.2 3.4.13 && refuses "FAIL  devalue: devalue@5.9.2 — the registry has no 5.9.2" age "$T/a.lock"; }
a_off_registry() { DP_REG="https://evil.example/dompurify.tgz" lock "$T/a.lock" 5.9.0 3.4.16 &&
  refuses "FAIL  dompurify: dompurify@3.4.16 — not a default-registry entry" age "$T/a.lock" dompurify@3.4.16; }
a_forged_deps() { DP_EXTRA_DEP=', "attacker-pkg": "*"' lock "$T/a.lock" 5.9.0 3.4.16 &&
  refuses "FAIL  dompurify: dompurify@3.4.16 — optionalDependencies differ from the registry's" age "$T/a.lock" dompurify@3.4.16; }
a_forged_same_version() { DP_EXTRA_DEP=', "attacker-pkg": "*"' lock "$T/a.lock" 5.9.0 3.4.13 &&
  refuses "FAIL  dompurify: dompurify@3.4.13 — optionalDependencies differ from the registry's" age "$T/a.lock"; }
a_forged_integrity() { lock "$T/a.lock" 5.9.3 3.4.13 && sed -i.bak 's/sha512-D5.9.3==/sha512-EVIL==/' "$T/a.lock" &&
  refuses "FAIL  devalue: devalue@5.9.3 — integrity differs from the registry's" age "$T/a.lock"; }
a_unchanged() { age "$T/base.lock" >"$T/g.out" && grep -qx "OK    no package entry changed" "$T/g.out"; }
row "age: a 10-day-old release added -> pass" a_old
row "age: a 1-day-old release added -> refused" a_young
row "age: a 1-hour-old release that is exactly the dry-run's target -> exempt" a_exempt
row "age: a fresher release of a fixed package than its target -> refused" a_other_version
row "age: a bare package name exempts nothing -> refused" a_name_only
row "age: exactly the minimum -> pass" a_boundary
row "age: one second under the minimum -> refused" a_boundary_minus
row "age: no registry answer -> refused (never passes on a missing answer)" a_no_answer
row "age: the registry has no such version -> refused" a_no_version
row "age: an added entry off the default registry -> refused, even when exempt" a_off_registry
row "registry: a forged dependency list on the fixed release -> refused, even when exempt" a_forged_deps
row "registry: a forged dependency list on an unchanged version -> refused" a_forged_same_version
row "registry: a forged integrity -> refused" a_forged_integrity
row "age: nothing changed -> pass, says so" a_unchanged

# ---- the MAJOR's shape end to end: a swap + a forged list ------------------
m_swap() { lock "$T/m.lock" 5.9.0 3.4.13 && sed -i.bak 's/"devalue": \["devalue@5.9.0"/"devalue": ["attacker-pkg@1.0.0"/' "$T/m.lock" &&
  refuses "devalue: devalue@5.9.0 -> attacker-pkg@1.0.0  \[the key names a different package than the id\]" guard "$T/m.lock"; }
m_nested_ok() { lock "$T/m.lock" 5.9.3 3.4.16 '"svelte/devalue": ["devalue@5.9.0", "", {}, "sha512-D5.9.0=="],' &&
  guard "$T/m.lock" >"$T/g.out" && grep -qx "svelte/devalue: (absent) -> devalue@5.9.0" "$T/g.out"; }
m_text() { lock "$T/m.lock" 5.9.3 3.4.16 '"evil```\n# Fixes #1": ["devalue@5.9.3", "", {}, "sha512-D5.9.3=="],' &&
  refuses "a key or id that is not a plain npm name@version" guard "$T/m.lock"; }
row "guard: a key swapped to another package (the adversarial read's MAJOR) -> refused" m_swap
row "guard: a nested key naming its own package -> allowed" m_nested_ok
row "guard: a key that would break out of the PR body's code fence -> refused" m_text

if [ "$fails" != 0 ]; then echo "$fails row(s) FAILED"; exit 1; fi
echo "all rows passed"
