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
#  22. its signed twin, the same tree                   → passes, while `%G?`
#      reads N for it (no allowedSignersFile: the lane's premise, asserted)
#  23. a PGP signature this clone cannot verify, the
#      shape of GitHub's web-flow merges                → passes (the server
#      verifies), while `%G?` reads N for it with no gpg to run (asserted)
#  24. the unsigned commit behind a signed tip          → blocked
#  25. … with that commit already on origin/main        → passes
#  26. two refs pushed, the unsigned commit the SECOND  → blocked
# Its scope: what neither an updated ref's old remote tip nor any
# remote-tracking ref holds (the unsigned commit pushed before the ruleset, as
# main's two were):
#  27. an update whose old remote tip holds it, no
#      remote-tracking ref                              → passes
#  28. a NEW branch cut from a remote-tracking ref that
#      holds it                                         → passes
#  29. … with an unsigned commit on top                 → blocked, only that one named
#  30. two refs over the unsigned commit                → blocked, named ONCE
#  31. an annotated tag at the unsigned commit          → blocked, the commit named:
#      stricter than the server, on purpose (the ruleset never judges a tag push)
#  32. a new branch, no remote-tracking ref at all      → passes, with a loud SKIP
# Its parse:
#  33. a Latin-1 byte in the commit's author, the hook
#      in a UTF-8 locale                                → blocked, named (the awk runs
#      in the C locale: macOS awk under UTF-8 dies on that record; where this
#      host's awk reads the byte, or en_US.UTF-8 is missing, the row says it
#      does not discriminate here)
#  34. the parse fails (an awk that exits 2)            → passes, with a loud SKIP
#  36. the parse fails having named one (an awk that
#      prints a name, then exits 2)                     → blocked, the refusal says
#      the list may be incomplete
#  35. the walk fails (a signed tip whose parent object
#      is gone), naming no one                          → passes, with a loud SKIP
#      (the object must be loose: g() turns automatic repacks off, and the row
#      fails as an instrument problem if the object is still readable once
#      deleted)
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
# No automatic repack may pack the loose object row 35 deletes: gc.auto=0 stops
# gc's, and maintenance.auto=false stops the run a commit starts, which on git
# 2.54 is a geometric repack that gc.auto=0 does not stop (measured
# 2026-10-23). A -c here overrides one inherited through GIT_CONFIG_PARAMETERS.
g() { git -C "$repo" -c user.name=t -c user.email=t@t -c commit.gpgsign=true \
        -c gpg.format=ssh -c user.signingkey="$root/key" \
        -c gc.auto=0 -c maintenance.auto=false "$@"; }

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
zero=0000000000000000000000000000000000000000
remote_tip="$base"   # the remote's tip for each pushed ref; $zero: a ref new to it

commit_with() { # $1 verdict, $2 record file name → prints the new sha
  echo "$1" >"$repo/verdict"
  echo "{}" >"$repo/docs/prds/t/results/$2"
  g add -A && g commit -qm "$2" && g rev-parse HEAD
}

run_hook() { # $@ the pushed refs' tip shas, one stdin line each → the hook's exit status
  local rc=0 sha lines=""
  for sha in "$@"; do lines+="refs/heads/x $sha refs/heads/x $remote_tip"$'\n'; done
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
     && grep -qF -- "refuses these too on a branch push (it never judges a tag push):" "$root/out" \
     && grep -qF -- "'git commit --amend -S' when it is your" "$root/out" \
     && grep -qF -- "newest commit. An older one needs a rebase, and a rebase across a merge of main can copy main's commits;" "$root/out" \
     && grep -qF -- "why there is no one-line recipe here: owed/release-readiness/t9/21." "$root/out" \
     && grep -qF -- "Never 'git commit-tree' + 'update-ref': plumbing skips signing and the commit-msg hook." "$root/out" \
     && grep -qF -- "One already pushed reads as new until this clone fetches it: 'git fetch' first." "$root/out" \
     && ! grep -qF -- "git rebase" "$root/out" && ! grep -qF -- "failed partway" "$root/out" && echo yes || echo no)"
row "22 its signed twin, no allowedSignersFile → passes" 0 "$(run_hook "$signed")"
row "22 … while %G? reads N for it (the premise)" N \
  "$(g log -1 --format=%G? "$signed" 2>/dev/null)"
# A signature nobody here can check, as GitHub's web-flow merges read `E`.
forged="$(printf '%s\n' "tree $(g rev-parse "$signed^{tree}")" "parent $base" \
  "author t <t@t> 1700000000 +0000" "committer t <t@t> 1700000000 +0000" \
  "gpgsig -----BEGIN PGP SIGNATURE-----" " " " bm90IGEgcmVhbCBzaWduYXR1cmU=" \
  " -----END PGP SIGNATURE-----" "" "signed by a key this clone cannot check" \
  | g hash-object -t commit -w --stdin)"
row "23 a PGP signature this clone cannot verify → passes" 0 "$(run_hook "$forged")"
row "23 … while %G? reads N for it with no gpg to run" N \
  "$(g -c gpg.program="$root/no-gpg" log -1 --format=%G? "$forged" 2>/dev/null)"
g checkout -q -b sig-over "$unsigned"
over="$(note "signed, over the unsigned one" sig.txt)"
row "24 an unsigned commit behind a signed tip → blocked" 1 "$(run_hook "$over")"
g update-ref refs/remotes/origin/main "$unsigned"   # as main's two are, by decision
row "25 that commit already on origin/main → passes" 0 "$(run_hook "$over")"
g update-ref -d refs/remotes/origin/main
row "26 two refs pushed, the unsigned commit the SECOND → blocked" 1 "$(run_hook "$signed" "$unsigned")"

# The lane's scope, with the unsigned commit already on the server.
remote_tip="$unsigned"
row "27 an update whose old remote tip holds it → passes" 0 "$(run_hook "$over")"
remote_tip=$zero
g update-ref refs/remotes/origin/main "$base"
g update-ref refs/remotes/origin/pushed "$over"
g checkout -q -b cut "$over"
cut="$(note "signed, on a branch cut from a pushed one" sig.txt)"
row "28 a new branch cut from a pushed branch that holds it → passes" 0 "$(run_hook "$cut")"
plumbed="$(g commit-tree "$(g rev-parse "$cut^{tree}")" -p "$cut" -m "plumbing on the new branch")"
row "29 … with an unsigned commit on top → blocked" 1 "$(run_hook "$plumbed")"
row "29 … only that one named" yes \
  "$(grep -q "${plumbed:0:12} plumbing on the new branch" "$root/out" \
     && ! grep -q "${unsigned:0:12}" "$root/out" && echo yes || echo no)"
g update-ref -d refs/remotes/origin/pushed
row "30 two refs over the unsigned commit → blocked" 1 "$(run_hook "$over" "$cut")"
row "30 … named once" 1 "$(grep -c "${unsigned:0:12} recommitted by plumbing" "$root/out")"
g -c tag.gpgSign=false tag -a -m "a tag" unsigned-tag "$unsigned"
row "31 an annotated tag at the unsigned commit → blocked (stricter than the server, on purpose)" 1 \
  "$(run_hook "$(g rev-parse unsigned-tag)")"
row "31 … the commit named" yes \
  "$(grep -q "${unsigned:0:12} recommitted by plumbing" "$root/out" && echo yes || echo no)"
g update-ref -d refs/remotes/origin/main
# With no remote-tracking ref every lane runs unscoped, so win needs a gate.sh.
printf '#!/bin/sh\nexit 0\n' >"$repo/scripts/gate.sh"; chmod +x "$repo/scripts/gate.sh"
row "32 a new branch, no remote-tracking ref at all → passes" 0 "$(run_hook "$unsigned")"
row "32 … with a loud SKIP" yes \
  "$(grep -qF "SKIPPED the signature check at ${unsigned:0:12} — no remote-tracking ref to scope against." "$root/out" \
     && ! grep -q "NO signature" "$root/out" && echo yes || echo no)"
rm -f "$repo/scripts/gate.sh"
remote_tip="$base"

# The lane's parse. A header byte that is not UTF-8 (git's own commands repair
# one; hash-object and other tools do not), with the hook in a UTF-8 locale:
lat="$(printf '%s\n' "tree $(g rev-parse "$signed^{tree}")" "parent $base" \
  "author Jos$(printf '\351') <j@t> 1700000000 +0000" "committer t <t@t> 1700000000 +0000" \
  "" "a Latin-1 byte in its author" | g hash-object -t commit -w --stdin)"
# The row discriminates only where awk dies on that byte in en_US.UTF-8, as
# macOS awk does on a regex match. mawk and gawk read it, and a host without
# the locale runs awk in C, so there the row says it does not discriminate.
why=""
if ! grep -qixE 'en_US\.utf-?8' <<<"$(locale -a 2>/dev/null)"; then
  why=" (not discriminating here: en_US.UTF-8 is not installed)"
elif printf 'Jos\351\n' | LC_ALL=en_US.UTF-8 awk '/^gpgsig/' >/dev/null 2>&1; then
  why=" (not discriminating here: this awk reads the byte in en_US.UTF-8)"
fi
row "33 a Latin-1 byte in its author, a UTF-8 locale → blocked$why" 1 \
  "$(export LC_ALL=en_US.UTF-8; run_hook "$lat")"
row "33 … named" yes "$(grep -q "${lat:0:12} a Latin-1 byte in its author" "$root/out" && echo yes || echo no)"
# The parse fails: an awk that exits 2 (a missing one exits 127).
printf '#!/bin/sh\nexit 2\n' >"$shims/awk"; chmod +x "$shims/awk"
row "34 the parse fails (an awk that exits 2) → passes" 0 "$(run_hook "$unsigned")"
row "34 … with a loud SKIP" yes \
  "$(grep -qF "SKIPPED the signature check — the commit walk or its parse failed (above)." "$root/out" \
     && echo yes || echo no)"
# … having named one first, as an awk does when the walk dies partway.
printf '#!/bin/sh\necho "            0123456789ab named before the failure"\nexit 2\n' >"$shims/awk"
row "36 the parse fails having named one → blocked" 1 "$(run_hook "$unsigned")"
row "36 … the refusal says the list may be incomplete" yes \
  "$(grep -q "0123456789ab named before the failure" "$root/out" \
     && grep -qF "The commit walk or its parse failed partway (above), so this list may be incomplete," "$root/out" \
     && grep -qF "and its last entry may be a commit the walk could not read." "$root/out" \
     && ! grep -q "SKIPPED the signature check" "$root/out" && echo yes || echo no)"
rm -f "$shims/awk"
# The walk fails, naming no one: a signed tip whose parent object is gone (the
# last row, since it breaks this repo's history).
g checkout -q -b gone "$base"
lost="$(note "signed, its object about to go" gone.txt)"
kept="$(note "signed, over the lost one" gone.txt)"
# -f: git writes loose objects read-only, so a plain rm would ask on a terminal.
rm -f "$repo/.git/objects/${lost:0:2}/${lost:2}"
if ! g cat-file -e "$lost" 2>/dev/null; then
  row "35 the walk fails (a parent object gone) → passes" 0 "$(run_hook "$kept")"
  row "35 … with a loud SKIP" yes \
    "$(grep -qF "SKIPPED the signature check — the commit walk or its parse failed (above)." "$root/out" \
       && echo yes || echo no)"
else
  echo "FAIL 35: the instrument, not the hook: ${lost:0:12} is still readable (packed?), so the row cannot take it away"
  fail=1
fi
g checkout -q main

# Nothing left behind: every temporary worktree was removed.
[[ "$(g worktree list | wc -l | tr -d ' ')" == 1 ]] || { echo "FAIL a temporary worktree was left registered"; g worktree list; fail=1; }

((fail == 0)) && echo "pre-push-table: OK (37 rows)"
exit "$fail"
