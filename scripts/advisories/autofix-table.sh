#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The table over the advisories lane's frontend-autofix scripts:
# bun-lock-guard.ts against synthetic lockfiles, audit-delta.sh against
# synthetic audits, bun-lock-age.ts against a file:// fake registry, and
# fetch-verified-lock.sh against a fake gh, check-bun-lock-age.sh against a
# fake `bun audit fix` in scratch git repos, plus bun's own lifecycle-script
# behaviour against a loopback fake registry.
# Each row discriminates a failure the lane must not have: a wide lockfile
# change (the #339/#706 shape: a peer bump dragging @tauri-apps/*) or a key
# swap passing the guard, a fix that adds an advisory or fixes none being
# offered, an empty audit read as clean, a young, forged or off-registry
# entry passing the registry + age check.
#
# No network beyond loopback: synthetic locks and audits, a file:// and a
# 127.0.0.1 fake registry. Needs bash, git, jq, openssl, tar and bun (BUN=... overrides; the lane runs it under the .bun-version
# pin in the verify job). One line per row, PASS/FAIL; exit 1 if any row
# failed.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 1
BUN="${BUN:-bun}"
GUARD="$PWD/scripts/advisories/bun-lock-guard.ts"

T="$(mktemp -d)"
LC_SRV=""
trap '[ -z "$LC_SRV" ] || kill "$LC_SRV" 2>/dev/null; rm -rf "$T"' EXIT
fails=0
row() { # row <name> <command...>: PASS iff the command succeeds
  local name="$1"; shift
  if "$@" >"$T/row.out" 2>&1; then echo "PASS  $name"; else echo "FAIL  $name"; sed 's/^/      /' "$T/row.out"; fails=$((fails + 1)); fi
}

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
d_brace_garbage() { printf '{}\ngarbage\n' >"$T/bg.json" && delta "$T/bg.json" && d_rc 2; }
d_error_object() { echo '{"error":"registry unreachable"}' >"$T/err.json" && delta "$T/err.json" && d_rc 2; }
row "delta: one advisory fixed, a human-required one left -> offered, the rest listed as remaining" d_partial
row "delta: everything fixed -> offered, nothing remaining" d_full
row "delta: nothing fixed -> exit 3, nothing offered" d_none
row "delta: the fix adds an advisory (while fixing others) -> exit 4, nothing offered" d_new
row "delta: an advisory on a different package counts as new -> exit 4" d_moved
row "delta: an empty audit file is never read as clean -> exit 2" d_empty
row "delta: a non-object audit output -> exit 2" d_garbled
row "delta: an error-shaped object is never read as clean -> exit 2" d_error_object
row "delta: an empty object followed by garbage is never read as clean -> exit 2" d_brace_garbage

# ---- bun-lock-age.ts against a file:// fake registry --------------------
AGE="$PWD/scripts/advisories/bun-lock-age.ts"
NOW=1792929600 # 2026-10-25T12:00:00Z
DP_OPT='{"@types/trusted-types":"^2.0.7"}'
mkdir -p "$T/npm"
# release <name> <version> <seconds before NOW> <integrity> [optionalDependencies json] [dependencies json]:
# add one version to the fake packument, matching what lock() writes for it.
release() {
  local f="$T/npm/${1//\//%2f}"
  [ -s "$f" ] || echo '{"time":{},"versions":{}}' >"$f"
  jq --arg v "$2" --arg t "$(jq -nr --argjson s "$((NOW - $3))" '$s | todateiso8601')" --arg i "$4" \
    --argjson o "${5:-null}" --argjson d "${6:-null}" \
    '.time[$v] = $t | .versions[$v] = ({dist: {integrity: $i}} + (if $o then {optionalDependencies: $o} else {} end) + (if $d then {dependencies: $d} else {} end))' \
    "$f" >"$f.new" && mv "$f.new" "$f"
}
release devalue 5.9.0 $((400 * 86400)) sha512-D5.9.0==
release devalue 5.9.3 $((10 * 86400)) sha512-D5.9.3==
release devalue 5.9.4 $((1 * 86400)) sha512-D5.9.4==
release dompurify 3.4.13 $((400 * 86400)) sha512-E3.4.13== "$DP_OPT"
release dompurify 3.4.16 3600 sha512-E3.4.16== "$DP_OPT"
# The real dompurify@3.4.17 shape: the optional dependency repeated under dependencies.
release dompurify 3.4.17 3600 sha512-E3.4.17== "$DP_OPT" "$DP_OPT"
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
a_dup_optional() { lock "$T/a.lock" 5.9.0 3.4.17 && age "$T/a.lock" dompurify@3.4.17 >"$T/g.out" &&
  grep -q "OK    dompurify: dompurify@3.4.17 — matches the registry" "$T/g.out"; }
a_dup_optional_forged() { DP_EXTRA_DEP=', "attacker-pkg": "*"' lock "$T/a.lock" 5.9.0 3.4.17 &&
  refuses "FAIL  dompurify: dompurify@3.4.17 — optionalDependencies differ" age "$T/a.lock" dompurify@3.4.17; }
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
row "registry: an optional dependency the registry repeats under dependencies (dompurify@3.4.17) -> pass" a_dup_optional
row "registry: that shape with a forged extra optional dependency -> still refused" a_dup_optional_forged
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
row "guard: a key that would break out of the summary's code fence -> refused" m_text

# ---- fetch-verified-lock.sh against a fake gh ------------------------------
FETCH="$PWD/scripts/advisories/fetch-verified-lock.sh"
mkdir -p "$T/fbin"
cat >"$T/fbin/gh" <<'EOF'
#!/usr/bin/env bash
# Answers `run view --json jobs --jq F`, `run view --job J --log`,
# `api <the run's artifacts> --jq F` and `run download --name N --dir D`
# from FAKE_* files; anything else fails.
jqf=""; job=""; dir=""; log=0
args=("$@")
while [ $# -gt 0 ]; do
  case "$1" in
    --jq) jqf="$2"; shift 2 ;; --job) job="$2"; shift 2 ;; --dir) dir="$2"; shift 2 ;;
    --log) log=1; shift ;; *) shift ;;
  esac
done
case "${args[0]} ${args[1]}" in
  "run view") if [ "$log" = 1 ]; then [ "$job" = 77 ] || exit 98; cat "$FAKE_LOG"; else jq -r "$jqf" "$FAKE_JOBS"; fi ;;
  "api --paginate") [ "${args[2]}" = "repos/o/r/actions/runs/123/artifacts?per_page=100" ] || exit 96
    [ -z "$FAKE_API_FAIL" ] || exit 1
    jq -r "$jqf" "$FAKE_ARTS" ;;
  "run download") case " ${args[*]} " in *" --name bun-autofix-verified "*) ;; *) exit 97 ;; esac
    [ -f "$FAKE_LOCK" ] || exit 0; cp "$FAKE_LOCK" "$dir/bun.lock" ;;
  *) echo "fake gh: unexpected: ${args[*]}" >&2; exit 99 ;;
esac
EOF
chmod +x "$T/fbin/gh"
mkdir -p "$T/repo/app" && echo '{"base":1}' >"$T/repo/app/bun.lock"
printf '{"fixed":1}\n' >"$T/fetched.lock"
FSHA="$(openssl dgst -sha256 -r "$T/fetched.lock" | cut -d' ' -f1)"
arts() { # arts <n>: the run lists n artifacts named bun-autofix-verified (and the hand-off)
  jq -n --argjson n "$1" '{artifacts: ([{id: 1, name: "bun-autofix"}] + [range($n) | {id: (. + 10), name: "bun-autofix-verified"}])}' >"$T/arts.json"; }
jobs_json() { arts 1 && jq -n --arg c "$1" '{jobs: [{name: "frontend-autofix", conclusion: "success", databaseId: 76}, {name: "frontend-autofix-verify", conclusion: $c, databaseId: 77}]}' >"$T/jobs.json"; }
fetch() { # fetch <log text>: run the script in the scratch repo; the copy lands in $T/repo/app/bun.lock
  printf '%s\n' "$1" >"$T/flog.txt"; echo '{"base":1}' >"$T/repo/app/bun.lock"
  (cd "$T/repo" && env PATH="$T/fbin:$PATH" FAKE_JOBS="$T/jobs.json" FAKE_LOG="$T/flog.txt" FAKE_LOCK="$T/fetched.lock" FAKE_ARTS="$T/arts.json" FAKE_API_FAIL="${FAKE_API_FAIL:-}" bash "$FETCH" 123 o/r)
}
copied() { cmp -s "$T/repo/app/bun.lock" "$T/fetched.lock"; }
untouched() { [ "$(cat "$T/repo/app/bun.lock")" = '{"base":1}' ]; }
f_ok() { jobs_json success && fetch "2026-10-22T07:00:00Z VERIFIED-SHA256 $FSHA" >"$T/g.out" 2>&1 && copied; }
f_verify_failed() { jobs_json failure && ! fetch "x VERIFIED-SHA256 $FSHA" >"$T/g.out" 2>&1 && untouched &&
  grep -q "no successful frontend-autofix-verify job" "$T/g.out"; }
f_no_line() { jobs_json success && ! fetch "nothing here" >"$T/g.out" 2>&1 && untouched &&
  grep -q "exactly one VERIFIED-SHA256 line" "$T/g.out"; }
f_two_lines() { jobs_json success && ! fetch "$(printf 'a VERIFIED-SHA256 %s\nb VERIFIED-SHA256 %064d' "$FSHA" 0)" >"$T/g.out" 2>&1 && untouched &&
  grep -q "exactly one VERIFIED-SHA256 line" "$T/g.out"; }
f_mismatch() { jobs_json success && ! fetch "a VERIFIED-SHA256 $(printf '%064d' 0)" >"$T/g.out" 2>&1 && untouched &&
  grep -q "the artifact hashes to $FSHA" "$T/g.out"; }
f_two_verify_jobs() { jq -n '{jobs: [{name: "frontend-autofix-verify", conclusion: "success", databaseId: 77}, {name: "frontend-autofix-verify", conclusion: "success", databaseId: 78}]}' >"$T/jobs.json" &&
  ! fetch "x VERIFIED-SHA256 $FSHA" >"$T/g.out" 2>&1 && untouched && grep -q "no successful frontend-autofix-verify job" "$T/g.out"; }
f_no_lock_in_artifact() { jobs_json success && mv "$T/fetched.lock" "$T/fetched.lock.away" &&
  ! fetch "x VERIFIED-SHA256 $FSHA" >"$T/g.out" 2>&1; rc=$?; mv "$T/fetched.lock.away" "$T/fetched.lock"; [ "$rc" = 0 ] && untouched &&
  grep -q "the bun-autofix-verified artifact holds no bun.lock" "$T/g.out"; }
f_bad_run() { echo '{"base":1}' >"$T/repo/app/bun.lock" && ! (cd "$T/repo" && PATH="$T/fbin:$PATH" bash "$FETCH" '1;rm' o/r) >"$T/g.out" 2>&1 && untouched; }
row "fetch: verify succeeded, its log's sha matches the artifact -> copied" f_ok
row "fetch: the verify job did not succeed -> nothing copied" f_verify_failed
row "fetch: no VERIFIED-SHA256 line in the verify job's log -> nothing copied" f_no_line
row "fetch: two different VERIFIED-SHA256 lines -> nothing copied" f_two_lines
row "fetch: the artifact does not hash to the logged sha -> nothing copied" f_mismatch
row "fetch: two jobs named frontend-autofix-verify -> nothing copied" f_two_verify_jobs
row "fetch: the artifact holds no bun.lock -> nothing copied" f_no_lock_in_artifact
f_two_artifacts() { jobs_json success && arts 2 && ! fetch "x VERIFIED-SHA256 $FSHA" >"$T/g.out" 2>&1 && untouched &&
  grep -q "lists 2 artifacts named bun-autofix-verified, not exactly one" "$T/g.out"; }
f_no_artifact() { jobs_json success && arts 0 && ! fetch "x VERIFIED-SHA256 $FSHA" >"$T/g.out" 2>&1 && untouched &&
  grep -q "lists 0 artifacts named bun-autofix-verified, not exactly one" "$T/g.out"; }
row "fetch: a run id that is not a number -> nothing copied" f_bad_run
row "fetch: two artifacts named bun-autofix-verified (the t9/31 drill's shape), even with the hash matching -> nothing copied" f_two_artifacts
row "fetch: no artifact of that name -> nothing copied" f_no_artifact
f_list_fails() { jobs_json success && ! FAKE_API_FAIL=1 fetch "x VERIFIED-SHA256 $FSHA" >"$T/g.out" 2>&1 && untouched &&
  grep -q "could not list run 123's artifacts" "$T/g.out"; }
row "fetch: the artifact listing fails -> nothing copied" f_list_fails

# ---- check-bun-lock-age.sh: a person's bun.lock change, in a scratch repo ----
# The PR gate (ci.yml's app job) over bun-lock-age.ts: the age exemption is
# exactly the targets of `bun audit fix --dry-run` over the BASE lock. A
# fake bun answers that one command from FAKE_PLAN (and records the lock it
# was run over); anything else runs the real bun.
PRGATE="$PWD/scripts/check-bun-lock-age.sh"
cat >"$T/fbin/bun" <<'EOF'
#!/usr/bin/env bash
if [ "$1 $2 $3 $4" = "audit fix --dry-run --json" ]; then
  cp bun.lock "$FAKE_SEEN"
  [ -z "${FAKE_PLAN_WRITES:-}" ] || echo '{}' >bun.lock
  [ -z "${FAKE_PLAN_INSTALLS:-}" ] || mkdir node_modules
  cat "$FAKE_PLAN"
  exit 1
fi
exec "$REAL_BUN" "$@"
EOF
chmod +x "$T/fbin/bun"
REAL_BUN="$(command -v "$BUN")"
b_repo() { # a scratch repo whose base commit holds app/ with base.lock
  B="$T/b$RANDOM$RANDOM"
  mkdir -p "$B/app" && cp "$T/base.lock" "$B/app/bun.lock" && echo '{"name":"app"}' >"$B/app/package.json" &&
    printf '[install]\nminimumReleaseAge = 259200\n' >"$B/app/bunfig.toml" &&
    (cd "$B" && git init -q && git config user.email t@t && git config user.name t && git config commit.gpgsign false &&
      git add -A && git commit -qm base)
}
plan() { jq -n '{dryRun: true, fixes: [$ARGS.positional[] | split("@") | {name: .[0], to: .[1]}]}' --args "$@" >"$T/plan.json"; }
prgate() { # prgate: run the gate in $B against its base commit
  (cd "$B" && env PATH="$T/fbin:$PATH" BUN="$T/fbin/bun" REAL_BUN="$REAL_BUN" FAKE_PLAN="$T/plan.json" FAKE_SEEN="$T/seen.lock" \
    NOW_EPOCH="$NOW" NPM_REGISTRY="file://$T/npm" bash "$PRGATE" HEAD)
}
b_unchanged() { b_repo && rm -f "$T/seen.lock" && prgate >"$T/g.out" 2>&1 &&
  grep -qx "OK    app/bun.lock unchanged since HEAD" "$T/g.out" && [ ! -e "$T/seen.lock" ]; }
b_old() { b_repo && plan && lock "$B/app/bun.lock" 5.9.3 3.4.13 && prgate >"$T/g.out" 2>&1 &&
  grep -qx "OK    devalue: devalue@5.9.3 — matches the registry; published 10 d ago" "$T/g.out"; }
b_young() { b_repo && plan && lock "$B/app/bun.lock" 5.9.4 3.4.13 &&
  refuses "FAIL  devalue: devalue@5.9.4 — published 24 h ago, under the 72 h minimum" prgate; }
b_target() { b_repo && plan dompurify@3.4.16 && lock "$B/app/bun.lock" 5.9.0 3.4.16 && prgate >"$T/g.out" 2>&1 &&
  grep -q "OK    dompurify: dompurify@3.4.16 — matches the registry; the lowest safe release of a package this fix clears, age-exempt" "$T/g.out"; }
b_not_target() { b_repo && plan dompurify@3.4.14 && lock "$B/app/bun.lock" 5.9.0 3.4.16 &&
  refuses "FAIL  dompurify: dompurify@3.4.16 — published 1 h ago" prgate; }
b_over_base() { b_repo && rm -f "$T/seen.lock" && plan && lock "$B/app/bun.lock" 5.9.3 3.4.13 && prgate >"$T/g.out" 2>&1 &&
  cmp -s "$T/seen.lock" "$T/base.lock"; }
b_no_plan() { b_repo && echo '{}' >"$T/plan.json" && lock "$B/app/bun.lock" 5.9.3 3.4.13 &&
  refuses "FAIL  bun audit fix --dry-run gave no plan over HEAD's lock" prgate; }
b_plan_writes() { b_repo && plan && lock "$B/app/bun.lock" 5.9.3 3.4.13 &&
  FAKE_PLAN_WRITES=1 refuses "FAIL  bun audit fix --dry-run wrote to its copy" prgate; }
b_base_lacks() { # b_base_lacks <file>: the base commit has no app/<file>; the change adds a lock
  b_repo && (cd "$B" && git rm -q "app/$1" && git commit -qm "no $1") && plan &&
    lock "$B/app/bun.lock" 5.9.3 3.4.13 && (cd "$B" && git add app/bun.lock) &&
    refuses "FAIL  app/$1 is not at HEAD: no plan to read" prgate; }
b_no_base_lock() { b_base_lacks bun.lock; }
b_no_base_manifest() { b_base_lacks package.json; }
b_no_base_bunfig() { b_base_lacks bunfig.toml; }
b_plan_installs() { b_repo && plan && lock "$B/app/bun.lock" 5.9.3 3.4.13 &&
  FAKE_PLAN_INSTALLS=1 refuses "FAIL  bun audit fix --dry-run wrote to its copy" prgate; }
row "pr gate: app/bun.lock unchanged -> pass, no plan read" b_unchanged
row "pr gate: a 10-day-old release added -> pass" b_old
row "pr gate: a 1-day-old release added -> refused" b_young
row "pr gate: a 1-hour-old release that is exactly the base dry-run's target -> exempt" b_target
row "pr gate: a fresher release than the dry-run's target -> refused" b_not_target
row "pr gate: the dry-run runs over the BASE lock, not the PR's" b_over_base
row "pr gate: the dry-run gives no plan -> refused" b_no_plan
row "pr gate: the dry-run writes to its copy -> refused" b_plan_writes
row "pr gate: the dry-run creates node_modules in its copy -> refused" b_plan_installs
row "pr gate: the base has no app/bun.lock -> refused, no plan to read" b_no_base_lock
row "pr gate: the base has no app/package.json -> refused, no plan to read" b_no_base_manifest
row "pr gate: the base has no app/bunfig.toml -> refused, no plan to read" b_no_base_bunfig

# ---- bun's lifecycle-script behaviour, which the lane relies on -----------
# The fix job runs no package code because every install passes
# --ignore-scripts. Pinned against the bun in use (a .bun-version bump re-runs
# it): a loopback fake registry serves a package named esbuild (on bun's
# default trusted list; trustedDependencies makes it trusted here too) whose
# postinstall writes a marker. The control row proves the instrument fires.
mkdir -p "$T/lc/pkg/package"
cat >"$T/lc/pkg/package/package.json" <<'EOF'
{"name":"esbuild","version":"0.0.1","scripts":{"postinstall":"node -e \"require('fs').writeFileSync(process.env.MARK,'ran')\""}}
EOF
(cd "$T/lc/pkg" && tar czf ../esbuild-0.0.1.tgz package)
LC_INTEG="sha512-$(openssl dgst -sha512 -binary "$T/lc/esbuild-0.0.1.tgz" | base64 | tr -d '\n')"
"$BUN" -e "
const [integ, dir] = process.argv.slice(1);
const s = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(r) {
  const p = new URL(r.url).pathname;
  if (p === '/esbuild') return Response.json({ name: 'esbuild', 'dist-tags': { latest: '0.0.1' },
    versions: { '0.0.1': { name: 'esbuild', version: '0.0.1', scripts: { postinstall: 'x' },
      dist: { tarball: 'http://127.0.0.1:' + s.port + '/esbuild-0.0.1.tgz', integrity: integ } } } });
  if (p === '/esbuild-0.0.1.tgz') return new Response(Bun.file(dir + '/esbuild-0.0.1.tgz'));
  return new Response('not found', { status: 404 }); } });
await Bun.write(dir + '/port', String(s.port));
await Bun.sleep(600000);" "$LC_INTEG" "$T/lc" &
LC_SRV=$!
for _ in $(seq 100); do [ -s "$T/lc/port" ] && break; sleep 0.1; done
lc_install() { # lc_install <name> <bun install flags...>: 0 iff the postinstall marker appeared
  local d="$T/lc/$1"; shift
  mkdir -p "$d" && printf '{"name":"p","dependencies":{"esbuild":"0.0.1"},"trustedDependencies":["esbuild"]}' >"$d/package.json"
  printf '[install]\nregistry = "http://127.0.0.1:%s/"\n' "$(cat "$T/lc/port")" >"$d/bunfig.toml"
  (cd "$d" && MARK="$d/marker" "$BUN" install "$@" >"$d/out.txt" 2>&1) || { cat "$d/out.txt"; return 2; }
  [ -e "$d/marker" ]
}
lc_control() { lc_install control; }
lc_ignored() { lc_install ignored --ignore-scripts; [ $? = 1 ]; }
lc_frozen_ignored() { lc_install frozen --ignore-scripts && return 1; rm -rf "$T/lc/frozen/node_modules" "$T/lc/frozen/marker" &&
  lc_install frozen --frozen-lockfile --ignore-scripts; [ $? = 1 ]; }
row "lifecycle: a trusted dependency's postinstall runs without --ignore-scripts (the instrument fires)" lc_control
row "lifecycle: --ignore-scripts runs no dependency script, trusted ones included" lc_ignored
row "lifecycle: --frozen-lockfile --ignore-scripts runs none either (the fix job's re-install)" lc_frozen_ignored
kill "$LC_SRV" 2>/dev/null; wait "$LC_SRV" 2>/dev/null || true

if [ "$fails" != 0 ]; then echo "$fails row(s) FAILED"; exit 1; fi
echo "all rows passed"
