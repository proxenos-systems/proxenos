#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The pre-push hook's evidence lane, as a hermetic table: a throwaway repo,
# a FAKE `tools/evidence/evidence.mjs` whose verdict is a file in the tree it
# runs in, and the hook fed the stdin git would feed it. No network, no real
# records, no gate. Every commit is signed with a throwaway SSH key the table
# generates, since the signatures lane refuses an unsigned one; no
# gpg.ssh.allowedSignersFile is configured anywhere.
#
#   bash .githooks/pre-push-table.sh
#
# Rows (gortyn/4.6 review F-48, F-49):
#   1. the pushed commit is bad, the dirty working tree is good  → blocked
#   2. the pushed commit is good, the dirty working tree is bad  → passes
#   3. `git push origin other` from a good HEAD, `other` bad       → blocked
#   5. two refs in one push, the second tip bad                  → blocked
#   4. a changed-path list far past the pipe buffer, the evidence
#      path first, the pushed commit bad                           → blocked
#      (the lane must not be skipped by a SIGPIPE'd `printf | grep -q`)
#
# And the launchd lane (gortyn/6.5 close), with `uname`, `sw_vers` and `cargo`
# shimmed on PATH (every row above runs as a Linux host, so it stays silent):
#   6. a new macOS build, the tripwire passes   → passes, the build stamped,
#      the ONE test run with its opt-in variable set
#   7. the stamped build again                  → passes, no run
#   8. a new build, the tripwire fails (100)    → blocked, the stamp kept
#   9. a new build, cargo cannot build (101)    → passes (SKIP), the stamp kept
#  10. the stamped build, the push touches selfhost → runs
#  11. a Linux host with no stamp               → no run
#
# And the addresses lane (release-readiness T9), with the real
# scripts/check-private-addresses.py copied in and a denylist in $root:
#  12. a push adding a private literal                 → blocked
#      (and again with the user's diff.noprefix set: the lane pins its prefixes)
#  13. the same line carrying the fixture marker       → passes
#  14. a push adding a denylisted public address       → blocked
#  15. a private literal added to an allow-listed file → passes (CI pins it)
#  16. a clean file, the commit MESSAGE carries a literal → blocked
#  17. that commit already on origin/main, a new clean one on top → passes
#
# And the avf lane, on the Darwin/arm64 shims with a FAKE scripts/gate.sh
# (gate.sh avf itself takes the mac-dev lock: scripts/gate-avf-lock-table.sh):
#  18. gate.sh avf exits 75 (the lock refused)    → blocked, said as a lock refusal
#  19. gate.sh avf passes                        → passes
#  20. gate.sh avf exits 2 (could not start)     → blocked, said as not started
#
# And the signatures lane (release-readiness t9/21), on a Linux host:
#  21. a `git commit-tree` commit, made under commit.gpgsign=true (plumbing
#      ignores it), whose body opens a line with "gpgsig" → blocked, named
#      with its subject, the porcelain fix given
#  22. its signed twin, the same tree                   → passes (`%G?` reads N
#      for it here, with no allowedSignersFile)
#  23. a PGP signature this clone cannot verify, the
#      shape of GitHub's web-flow merges                → passes (the server verifies)
#  24. the unsigned commit behind a signed tip          → blocked
#  25. … with that commit already on origin/main        → passes
#  26. two refs pushed, the unsigned commit the SECOND  → blocked
#  27. the refusal's re-sign recipe, run as printed after a merge of main
#                                                       → every commit signed,
#      no copy of main's commit, origin/main still in the branch
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
hook="$here/pre-push"
command -v node >/dev/null || { echo "pre-push-table: needs node" >&2; exit 2; }
command -v ssh-keygen >/dev/null || { echo "pre-push-table: needs ssh-keygen" >&2; exit 2; }

root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT
repo="$root/repo"
# Nothing from the invoking repository or the user's config may leak in.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
ssh-keygen -q -t ed25519 -N '' -C pre-push-table -f "$root/key"
g() { git -C "$repo" -c user.name=t -c user.email=t@t -c commit.gpgsign=true \
        -c gpg.format=ssh -c user.signingkey="$root/key" "$@"; }

# The launchd lane's host: files in $root decide what the shims answer.
shims="$root/bin"
mkdir -p "$shims"
# The shims' bodies are literal shell, expanded when a shim runs.
# shellcheck disable=SC2016
printf '#!/bin/sh\ncase "$1" in -m) echo arm64 ;; *) cat "%s/os" ;; esac\n' "$root" >"$shims/uname"
printf '#!/bin/sh\ncat "%s/build"\n' "$root" >"$shims/sw_vers"
# shellcheck disable=SC2016
printf '#!/bin/sh\necho "LIVE=${PROXENOS_LIVE_LAUNCHD_TESTS:-} $*" >>"%s/cargo.log"\nexit "$(cat "%s/cargo_rc")"\n' "$root" "$root" >"$shims/cargo"
chmod +x "$shims"/*
export PATH="$shims:$PATH"
echo Linux >"$root/os"; echo 0 >"$root/cargo_rc"; : >"$root/cargo.log"

mkdir -p "$repo/tools/evidence" "$repo/docs/prds/t/results" "$repo/scripts"
cp "$here/../scripts/check-private-addresses.py" "$repo/scripts/"
# The pre-push lane reads only the path from this entry; CI checks the digest.
printf 'grand.txt\t1\t0000000000000000\tfixture\n' >"$repo/scripts/private-address-allowlist.tsv"
export PROXENOS_ADDRESS_DENYLIST="$root/denylist"
git init -q -b main "$repo"
cat >"$repo/tools/evidence/evidence.mjs" <<'EOF'
import { readFileSync } from "node:fs";
process.exit(Number(readFileSync("verdict", "utf8").trim()));
EOF
echo 0 >"$repo/verdict"
g add -A && g commit -qm base
base="$(g rev-parse HEAD)"

commit_with() { # $1 verdict, $2 record file name → prints the new sha
  echo "$1" >"$repo/verdict"
  echo "{}" >"$repo/docs/prds/t/results/$2"
  g add -A && g commit -qm "$2" && g rev-parse HEAD
}

run_hook() { # $@ the pushed refs' tip shas, one stdin line each → the hook's exit status
  local rc=0 sha lines=""
  for sha in "$@"; do lines+="refs/heads/x $sha refs/heads/x $base"$'\n'; done
  (cd "$repo" && printf '%s' "$lines" | bash "$hook" origin unused >"$root/out" 2>&1) || rc=$?
  echo "$rc"
}

fail=0
row() { # $1 label, $2 want, $3 got
  if [[ "$2" == "$3" ]]; then echo "ok   $1"; else echo "FAIL $1: want exit $2, got $3"; sed 's/^/     | /' "$root/out"; fail=1; fi
}

# 1. The pushed commit is bad; the working tree is dirty and good.
bad="$(commit_with 1 r1.jsonl)"
echo 0 >"$repo/verdict"
row "1 pushed commit bad, dirty tree good → blocked" 1 "$(run_hook "$bad")"

# 2. The pushed commit is good; the working tree is dirty and bad.
good="$(commit_with 0 r2.jsonl)"
echo 1 >"$repo/verdict"
row "2 pushed commit good, dirty tree bad → passes" 0 "$(run_hook "$good")"
g checkout -q -- verdict

# 3. `git push origin other` from a clean, good HEAD.
g checkout -q -b other
other="$(commit_with 1 r3.jsonl)"
g checkout -q main
row "3 push of another branch that is bad, HEAD good → blocked" 1 "$(run_hook "$other")"

# 5. Two refs in one push: a good tip first, a bad one second — every
#    pushed ref's tip is checked, not only the first.
row "5 two refs pushed, the SECOND tip bad → blocked" 1 "$(run_hook "$good" "$other")"

# 4. ~200 KB of changed paths, the evidence record sorting first.
mkdir -p "$repo/zz"
for i in $(seq 1 3000); do : >"$repo/zz/an-unrelated-file-with-a-long-enough-name-to-fill-the-pipe-$i"; done
wide="$(commit_with 1 r4.jsonl)"
g checkout -q -- verdict 2>/dev/null || true
echo 0 >"$repo/verdict"
row "4 a changed list past the pipe buffer, commit bad → blocked" 1 "$(run_hook "$wide")"

# --- the launchd lane: a branch off base whose commits touch no evidence path.
g checkout -q -- verdict
g checkout -q -b launchd "$base"
note() { echo "$1" >>"$repo/$2"; g add -A && g commit -qm "$1" && g rev-parse HEAD; }
plain="$(note one notes.txt)"
stampf="$repo/.git/proxenos-launchd-tripwire"
calls() { grep -c . "$root/cargo.log" || true; }
echo Darwin >"$root/os"

echo 25A100 >"$root/build"; echo 0 >"$root/cargo_rc"; : >"$root/cargo.log"
row "6 a new macOS build, the tripwire passes → passes" 0 "$(run_hook "$plain")"
row "6 … the build is stamped" 25A100 "$(cat "$stampf" 2>/dev/null)"
row "6 … the one test ran, opted in" \
  "LIVE=1 nextest run -p proxenos-app --features desktop -E test(=launchd::tests::live_bootout_by_plist_path_returns_once_the_old_process_is_gone)" \
  "$(cat "$root/cargo.log")"

: >"$root/cargo.log"
row "7 the stamped build again → passes" 0 "$(run_hook "$plain")"
row "7 … with no run" 0 "$(calls)"

echo 25A200 >"$root/build"; echo 100 >"$root/cargo_rc"; : >"$root/cargo.log"
row "8 a new build, the tripwire fails → blocked" 1 "$(run_hook "$plain")"
row "8 … the stamp kept" 25A100 "$(cat "$stampf")"

echo 101 >"$root/cargo_rc"
row "9 a new build, cargo cannot build → passes (SKIP)" 0 "$(run_hook "$plain")"
row "9 … the stamp kept" 25A100 "$(cat "$stampf")"

echo 25A100 >"$root/build"; echo 0 >"$root/cargo_rc"; : >"$root/cargo.log"
mkdir -p "$repo/tools/selfhost"
guarded="$(note two tools/selfhost/selfhost)"
row "10 the stamped build, the push touches selfhost → runs" 1 "$(run_hook "$guarded" >/dev/null; calls)"

echo Linux >"$root/os"; rm -f "$stampf"; : >"$root/cargo.log"
row "11 a Linux host with no stamp → passes" 0 "$(run_hook "$plain")"
row "11 … with no run" 0 "$(calls)"

# --- the addresses lane: assembled, so this file carries no literal.
priv="192.168"; priv="$priv.1.2"; pub="203.0.113"; pub="$pub.50"
echo "$pub" >"$root/denylist"
# One branch off base per row: an earlier row's commit never rides along.
# `put` commits text under a fixed message; `say` commits clean text under
# the message given.
put() { echo "$1" >>"$repo/$2"; g add -A && g commit -qm "add $2" && g rev-parse HEAD; }
say() { echo clean >>"$repo/$2"; g add -A && g commit -qm "$1" && g rev-parse HEAD; }
g checkout -q -b a12 "$base"
row "12 a push adding a private literal → blocked" 1 "$(run_hook "$(put "host $priv" a.txt)")"
g checkout -q -b a12n "$base"
row "12n … with diff.noprefix set → still blocked" 1 \
  "$(c="$(put "host $priv" a.txt)"; GIT_CONFIG_PARAMETERS="'diff.noprefix=true'" run_hook "$c")"
g checkout -q -b a13 "$base"
row "13 the literal with the fixture marker → passes" 0 \
  "$(run_hook "$(put "host $priv private-address: fixture" a.txt)")"
g checkout -q -b a14 "$base"
row "14 a push adding a denylisted address → blocked" 1 "$(run_hook "$(put "relay $pub" a.txt)")"
g checkout -q -b a15 "$base"
row "15 a literal added to an allow-listed file → passes" 0 "$(run_hook "$(put "host $priv" grand.txt)")"
g checkout -q -b a16 "$base"
row "16 a commit message carrying a literal → blocked" 1 "$(run_hook "$(say "moved to $priv" a.txt)")"
old="$(g rev-parse HEAD)"
g update-ref refs/remotes/origin/main "$old"   # as if that commit had landed
row "17 the same message, already on origin/main → passes" 0 "$(run_hook "$(put "ok" b.txt)")"
g update-ref -d refs/remotes/origin/main

# --- the avf lane: the launchd stamp current, so only win and avf run.
g checkout -q -b avf "$base"
# shellcheck disable=SC2016  # the fake's body expands when it runs
printf '#!/bin/sh\ncase "$1" in avf) exit "$(cat "%s/avf_rc")" ;; esac\nexit 0\n' "$root" >"$repo/scripts/gate.sh"
chmod +x "$repo/scripts/gate.sh"
mkdir -p "$repo/crates/proxenos-sandbox"
sandbox="$(note avf crates/proxenos-sandbox/x.rs)"
echo Darwin >"$root/os"; echo 25A100 >"$root/build"; echo 25A100 >"$stampf"
echo 75 >"$root/avf_rc"
row "18 the mac-dev lock refused (75) → blocked" 1 "$(run_hook "$sandbox")"
row "18 … said as a lock refusal, not a red suite" yes \
  "$(grep -q 'fleet-lock refused the mac-dev lock' "$root/out" && ! grep -q 'AVF suite FAILED' "$root/out" && echo yes || echo no)"
echo 0 >"$root/avf_rc"
row "19 the AVF suite passes → passes" 0 "$(run_hook "$sandbox")"
echo 2 >"$root/avf_rc"
row "20 gate.sh avf could not start (2) → blocked" 1 "$(run_hook "$sandbox")"
row "20 … said as not started, not a red suite" yes \
  "$(grep -q 'could not start' "$root/out" && ! grep -q 'AVF suite FAILED' "$root/out" && echo yes || echo no)"
echo Linux >"$root/os"; rm -f "$stampf"
g checkout -q main

# --- the signatures lane: the 2026-10-14 rewrite's shape, a branch off base.
g checkout -q -b sig "$base"
signed="$(note "signed by porcelain" sig.txt)"
unsigned="$(g commit-tree "$(g rev-parse "$signed^{tree}")" -p "$base" \
  -m "recommitted by plumbing" -m "gpgsig opens this body line; it is no signature")"
row "21 a commit-tree commit (no signature) → blocked" 1 "$(run_hook "$unsigned")"
row "21 … named with its subject, the porcelain fix given" yes \
  "$(grep -q "${unsigned:0:12} recommitted by plumbing" "$root/out" \
     && grep -qF -- "git rebase --rebase-merges --exec 'git cat-file commit HEAD" "$root/out" && echo yes || echo no)"
row "22 its signed twin, no allowedSignersFile → passes" 0 "$(run_hook "$signed")"
# A signature nobody here can check, as GitHub's web-flow merges read `E`.
forged="$(printf '%s\n' "tree $(g rev-parse "$signed^{tree}")" "parent $base" \
  "author t <t@t> 1700000000 +0000" "committer t <t@t> 1700000000 +0000" \
  "gpgsig -----BEGIN PGP SIGNATURE-----" " " " bm90IGEgcmVhbCBzaWduYXR1cmU=" \
  " -----END PGP SIGNATURE-----" "" "signed by a key this clone cannot check" \
  | g hash-object -t commit -w --stdin)"
row "23 a PGP signature this clone cannot verify → passes" 0 "$(run_hook "$forged")"
g checkout -q -b sig-over "$unsigned"
over="$(note "signed, over the unsigned one" sig.txt)"
row "24 an unsigned commit behind a signed tip → blocked" 1 "$(run_hook "$over")"
g update-ref refs/remotes/origin/main "$unsigned"   # as main's two are, by decision
row "25 that commit already on origin/main → passes" 0 "$(run_hook "$over")"
g update-ref -d refs/remotes/origin/main
row "26 two refs pushed, the unsigned commit the SECOND → blocked" 1 "$(run_hook "$signed" "$unsigned")"
# 27. The refusal's re-sign recipe, run as printed, on the shape that broke an
#     earlier one: an unsigned commit, then a merge of main. Past-dated, so an
#     amend of a signed commit makes a new object (Ed25519 signatures are
#     deterministic) and a copy of main's commit cannot hide.
export GIT_AUTHOR_DATE=2026-01-01T00:00:00Z GIT_COMMITTER_DATE=2026-01-01T00:00:00Z
g checkout -q -b recipe-main "$base"; mtip="$(note "main moves on" m.txt)"
g checkout -q -b recipe "$base"; before="$(note "before the unsigned one" r.txt)"
echo u >"$repo/u.txt"; g add -A
g reset -q --hard "$(g commit-tree "$(g write-tree)" -p "$before" -m "unsigned, by plumbing")"
note "after it" r.txt >/dev/null; g merge -q --no-edit recipe-main >/dev/null
tip="$(note "after the merge" r.txt)"
unset GIT_AUTHOR_DATE GIT_COMMITTER_DATE
g update-ref refs/remotes/origin/main "$mtip"
run_hook "$tip" >/dev/null
cmd="$(sed -n "s/^ *\(git rebase --rebase-merges .*\) <the oldest one's parent>\$/\1/p" "$root/out")"
eval "g ${cmd#git } $before" >/dev/null 2>&1 || g rebase --abort >/dev/null 2>&1 || true
copies="$(g log --format=%s refs/remotes/origin/main..HEAD | grep -cx "main moves on" || true)"
unsigned_left=0
for c in $(g rev-list refs/remotes/origin/main..HEAD); do
  o="$(g cat-file commit "$c")"; case $'\n'"${o%%$'\n\n'*}" in *$'\ngpgsig'*) ;; *) unsigned_left=$((unsigned_left + 1)) ;; esac
done
row "27 the printed recipe after a merge of main → all signed, main's commit kept" "0 0 yes" \
  "$copies $unsigned_left $(g merge-base --is-ancestor "$mtip" HEAD && echo yes || echo no)"
g update-ref -d refs/remotes/origin/main
g checkout -q main

# Nothing left behind: every temporary worktree was removed.
[[ "$(g worktree list | wc -l | tr -d ' ')" == 1 ]] || { echo "FAIL a temporary worktree was left registered"; g worktree list; fail=1; }

((fail == 0)) && echo "pre-push-table: OK (28 rows)"
exit "$fail"
