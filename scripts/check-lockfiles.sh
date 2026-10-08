#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# check-lockfiles.sh — every checked-in Cargo.lock is already what cargo would
# write. `cargo metadata --locked` against the manifest beside each lock fails
# on any lock cargo would have to rewrite.
#
# Why: a build without `--locked` rewrites a stale lock silently and passes.
# The workspace lock is rebuilt by every local build, so its drift shows up as
# a diff; the out-of-workspace locks (the fuzz package, the iOS FFI shim, ee/,
# the spikes) are built rarely or only in CI, so theirs did not. gortyn/6.1
# gave proxenos-grants two normal dependencies (p256, sha2) and neither the
# fuzz nor the mesh-cert-ffi lock recorded the edges until the 0.29.0 bump
# found them; spikes/context-delta had not resolved since the 0.27.2 iroh pin.
#
# Rules:
#   - Locks are discovered, so a new lock is covered by construction: `git
#     ls-files`, or in a tree with no .git (tools/fleet/remote-gate's synced
#     copy) every Cargo.lock outside target/. A lock that is NOT its own
#     workspace's is skipped only by name, below, with its reason.
#   - A lock must sit at its manifest's workspace root. A lock inside another
#     workspace's tree is never read by cargo (the root's is), so checking it
#     with `--locked` would pass on the wrong file: that is a FAIL.
#   - Network only for what the cache lacks: with a warm cache this runs
#     offline (measured with every proxy pointed at a dead port); a graph the
#     cache has never held (ee/, a spike) is fetched once, like a first build.
#   - Run it BEFORE any cargo command that resolves without `--locked`
#     (clippy, check, tree): those rewrite a stale lock, and this would then
#     read the rewritten one. gate.sh and CI's license job run it first.
#   - Every other lock that builds proxenos-grants resolves Cargo.lock's
#     url/IDNA stack (IDNA_STACK, below) within the graph cargo resolves for
#     proxenos-grants, crate for crate, version for version, source for
#     source: the seat and mesh-root must derive the same endpoint host
#     (docs/architecture/invariants.md, the url/IDNA stack rule).
#   - Every lock's directory is in exactly one cargo entry of
#     .github/dependabot.yml: the one with security PRs off, or the one with
#     them on. A directory in neither falls to the repo-wide security-updates
#     toggle and gets PRs nobody decided on (#531/#532 arrived that way); one
#     in both gets whichever entry Dependabot reads. An exact directory there
#     with no lock is stale and FAILs too.

set -uo pipefail
cd "$(dirname "$0")/.." || exit 2
errf="$(mktemp)"
trap 'rm -f "$errf"' EXIT

# A lock that is not its own workspace's, and why.
skip_reason() {
  case "$1" in
    third_party/*/Cargo.lock)
      echo "vendored upstream tree, built only through the root [patch.crates-io]; its lock is upstream's (check-third-party-drift.sh holds the tree)" ;;
    *) return 1 ;;
  esac
}

# The url/IDNA stack: the crates whose code or Unicode data decide which host
# canonical_endpoint_host derives (ICU4X's icu_* crates join it by prefix, in
# case a lock ever selects that backend). A dependency of a stack crate that is
# in neither list FAILs until it is classified here.
IDNA_STACK=' url percent-encoding idna idna_adapter idna_mapping unicode-normalization unicode-bidi unicode-joining-type '
IDNA_INERT=' form_urlencoded serde serde_derive smallvec tinyvec utf8_iter '

# The url/IDNA stack of proxenos-grants as cargo resolves it from the lock in
# directory $1: sorted "name vX.Y.Z[ (source)]" lines for every stack crate
# reachable from proxenos-grants through normal and build edges, plus
# "UNCLASSIFIED <dep> under <crate>" for each dependency of one that neither
# list names. Cargo's own graph (`cargo tree --locked`), not a reparse of the
# lock: dev edges count nowhere (a workspace member's lock records its
# dev-dependencies, a path dependency's does not), a second version that only
# some other dependency pulls in is not in it, and a source other than the
# registry (a [patch] fork at the same version) shows on the line.
idna_stack() {
  cargo tree --locked --manifest-path "$1/Cargo.toml" -p proxenos-grants \
      -e normal,build --target all --prefix depth --format '{p}' 2>"$errf" |
    awk -v stack="$IDNA_STACK" -v inert="$IDNA_INERT" '
      function member(n) { return index(stack, " " n " ") || n ~ /^icu_/ }
      {
        match($0, /^[0-9]+/)
        d = substr($0, 1, RLENGTH) + 0
        pkg = substr($0, RLENGTH + 1)
        sub(/ \(\*\)$/, "", pkg)
        split(pkg, f, " ")
        at[d] = f[1]
        if (member(f[1])) print pkg
        if (d > 0 && member(at[d - 1]) && !member(f[1]) && !index(inert, " " f[1] " "))
          print "UNCLASSIFIED " f[1] " under " at[d - 1]
      }' | LC_ALL=C sort -u
}

# "<entry> <directory>" for each directory a cargo entry of dependabot.yml
# names, entries numbered in file order. A line reader for the file's own
# shape (two-space entries, four-space keys, six-space list items), not a
# YAML parser: a reshaped file reads as no entries and every lock FAILs, loudly.
dependabot_cargo_dirs() {
  awk '
    function value(v) { sub(/^ *(- *)?(directory: *)?/, "", v); sub(/ +#.*$/, "", v); gsub(/"/, "", v); return v }
    /^  - package-ecosystem:/ { n++; cargo = ($0 ~ /"?cargo"?$/); list = 0; next }
    !cargo { next }
    /^    directory:/ { print n, value($0); list = 0; next }
    /^    directories:/ { list = 1; next }
    list && /^      - / { print n, value($0); next }
    /^    [^ #]/ { list = 0 }
  ' .github/dependabot.yml
}

list_locks() {
  if [ -e .git ]; then
    git ls-files '*Cargo.lock'
  else
    find . -name Cargo.lock -not -path '*/target/*' | sed 's|^\./||' | LC_ALL=C sort
  fi
}

failed=0
checked=0
while IFS= read -r lock; do
  if why="$(skip_reason "$lock")"; then
    printf 'SKIP  %s — %s\n' "$lock" "$why"
    continue
  fi
  dir="$(dirname "$lock")"
  checked=$((checked + 1))
  # stdout only: a cargo or rustup warning on stderr would corrupt the path.
  if ! root="$(cargo locate-project --workspace --message-format plain \
        --manifest-path "$dir/Cargo.toml" 2>"$errf")"; then
    printf 'FAIL  %s — no workspace for its manifest:\n%s\n' "$lock" "$(head -8 "$errf")"
    failed=1
    continue
  fi
  if [ "$(cd "$(dirname "$root")" && pwd -P)" != "$(cd "$dir" && pwd -P)" ]; then
    printf 'FAIL  %s — cargo reads %s/Cargo.lock for this manifest, never this file\n' \
      "$lock" "$(dirname "$root")"
    failed=1
    continue
  fi
  if cargo metadata --locked --format-version 1 \
        --manifest-path "$dir/Cargo.toml" >/dev/null 2>"$errf"; then
    printf 'OK    %s\n' "$lock"
  else
    printf 'FAIL  %s — cargo would rewrite it (re-resolve it in %s with "cargo metadata", or "cargo update -p <crate>" for a conflict, and commit the lock):\n%s\n' \
      "$lock" "$dir" "$(head -8 "$errf")"
    failed=1
  fi
done < <(list_locks)

if ! root_stack="$(idna_stack .)"; then
  printf 'FAIL  Cargo.lock — cargo tree cannot resolve proxenos-grants'"'"' graph:\n%s\n' "$(head -8 "$errf")"
  failed=1
elif ! grep -q '^idna_adapter ' <<<"$root_stack"; then
  echo "FAIL  Cargo.lock — no idna_adapter in its url/IDNA stack: nothing to hold the other locks to"
  failed=1
elif grep -q '^UNCLASSIFIED ' <<<"$root_stack"; then
  printf 'FAIL  Cargo.lock — a url/IDNA stack crate has a dependency neither IDNA_STACK nor IDNA_INERT names (classify it in %s):\n%s\n' \
    "$0" "$(grep '^UNCLASSIFIED ' <<<"$root_stack")"
  failed=1
else
  while IFS= read -r lock; do
    [ "$lock" = Cargo.lock ] && continue
    skip_reason "$lock" >/dev/null && continue
    grep -qx 'name = "proxenos-grants"' "$lock" || continue
    dir="$(dirname "$lock")"
    # Versions and sources only: which dependencies are classified is the
    # root's check.
    if ! lock_stack="$(idna_stack "$dir")"; then
      printf 'FAIL  %s — cargo tree cannot resolve proxenos-grants'"'"' graph:\n%s\n' "$lock" "$(head -8 "$errf")"
      failed=1
      continue
    fi
    lock_stack="$(grep -v '^UNCLASSIFIED ' <<<"$lock_stack")"
    if delta="$(diff <(grep -v '^UNCLASSIFIED ' <<<"$root_stack") <(printf '%s\n' "$lock_stack"))"; then
      printf 'OK    %s — builds proxenos-grants on the url/IDNA stack Cargo.lock does\n' "$lock"
    else
      # The command per crate each graph holds exactly one version of, at
      # different versions; anything else (a crate one side lacks or holds
      # twice, a different source) comes down to the edge: re-resolve. The
      # maps are built with if/else, never `a[k] = (k in a) ? … : …`, whose
      # evaluation order mawk and busybox awk reverse.
      fix="$(awk 'NR == FNR { if ($1 in w) w[$1] = w[$1] "," $2; else w[$1] = $2; next }
                  { if ($1 in h) h[$1] = h[$1] "," $2; else h[$1] = $2 }
                  END { for (c in h) if ((c in w) && w[c] != h[c] && w[c] !~ /,/ && h[c] !~ /,/)
                          printf "        cargo update --manifest-path %s -p %s@%s --precise %s\n", m, c, substr(h[c], 2), substr(w[c], 2) }' \
               m="$dir/Cargo.toml" <(grep -v '^UNCLASSIFIED ' <<<"$root_stack") \
               <(printf '%s\n' "$lock_stack") | LC_ALL=C sort)"
      printf 'FAIL  %s — builds proxenos-grants on a different url/IDNA stack (< Cargo.lock, > this lock):\n%s\n      align it with:\n%s\n' \
        "$lock" "$delta" "${fix:-        cargo metadata --format-version 1 --manifest-path $dir/Cargo.toml >/dev/null   (re-resolve: a crate one side lacks comes from the idna_adapter edge; a different source, from a [patch] or a git or path dependency)}"
      failed=1
    fi
  done < <(list_locks)
fi

if [ ! -f .github/dependabot.yml ]; then
  echo "FAIL  .github/dependabot.yml — missing: every lock must be in one of its cargo entries"
  failed=1
else
  dirs="$(dependabot_cargo_dirs)"
  locks=0
  dfailed=0
  while IFS= read -r lock; do
    locks=$((locks + 1))
    d="/$(dirname "$lock")"; [ "$d" = /. ] && d=/
    # Globbing on purpose: an entry's directory may be a pattern (third_party/*).
    entries="$(while read -r n pat; do
                 # shellcheck disable=SC2053
                 [[ $d == $pat ]] && echo "$n"
               done <<<"$dirs" | LC_ALL=C sort -u | wc -l | tr -d ' ')"
    case "$entries" in
      1) ;;
      0) printf 'FAIL  %s — in neither cargo entry of .github/dependabot.yml: add %s to the one its comments say it belongs in\n' "$lock" "$d"
         dfailed=1 ;;
      *) printf 'FAIL  %s — %s is in %s cargo entries of .github/dependabot.yml; it belongs in exactly one\n' "$lock" "$d" "$entries"
         dfailed=1 ;;
    esac
  done < <(list_locks)
  while read -r n pat; do
    [ -n "$pat" ] || continue
    case "$pat" in *[*?[]*) continue ;; esac
    [ "$pat" = / ] && f=Cargo.lock || f="${pat#/}/Cargo.lock"
    if ! list_locks | grep -qxF "$f"; then
      printf 'FAIL  .github/dependabot.yml — cargo entry %s names %s, which holds no checked-in Cargo.lock\n' "$n" "$pat"
      dfailed=1
    fi
  done <<<"$dirs"
  if [ "$dfailed" -eq 0 ]; then
    printf 'OK    .github/dependabot.yml — each of the %s locks is in exactly one cargo entry\n' "$locks"
  else
    failed=1
  fi
fi

if [ "$checked" -eq 0 ]; then
  echo "FAIL  found no Cargo.lock to check"
  exit 1
fi
exit "$failed"
