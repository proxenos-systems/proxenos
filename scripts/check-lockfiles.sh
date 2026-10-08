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
#     url/IDNA stack (IDNA_STACK, below) within proxenos-grants' graph, crate
#     for crate, version for version: the seat and mesh-root must derive the
#     same endpoint host (docs/architecture/invariants.md, the url/IDNA stack
#     rule).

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

# The url/IDNA stack of proxenos-grants' graph in a lock: sorted "name
# version" lines for every stack crate reachable from proxenos-grants through
# the lock's dependency lists, plus "UNCLASSIFIED <dep> under <crate>" for
# each unclassified dependency of one. Scoped to that graph, not the whole
# file: a second version of a stack crate that only some other dependency
# pulls in (sqlx's stringprep, say) is not what canonical_endpoint_host runs.
idna_stack() {
  awk -v stack="$IDNA_STACK" -v inert="$IDNA_INERT" '
    function member(n) { return index(stack, " " n " ") || n ~ /^icu_/ }
    function flush() {
      if (name != "") { n++; nm[n] = name; vr[n] = version; dp[n] = deps; byname[name] = byname[name] " " n }
      name = ""; version = ""; deps = ""; indeps = 0
    }
    # A dependency entry is "name" when the lock holds one version of it, or
    # "name version [(source)]" when it holds several.
    function resolve(dn, dv,   cs, cn, x) {
      cn = split(byname[dn], cs, " ")
      for (x = 1; x <= cn; x++) if (cs[x] != "" && (dv == "" || vr[cs[x]] == dv)) return cs[x]
      return ""
    }
    /^\[\[package\]\]/ { flush(); next }
    /^name = /             { name = $3; gsub(/"/, "", name); next }
    /^version = /          { version = $3; gsub(/"/, "", version); next }
    /^dependencies = \[/   { indeps = 1; next }
    indeps && /^\]/        { indeps = 0; next }
    indeps                 { d = $0; gsub(/^[ \t]*"|",?[ \t]*$/, "", d); deps = deps "|" d; next }
    END {
      flush()
      head = 0; tail = 0
      k = split(byname["proxenos-grants"], roots, " ")
      for (x = 1; x <= k; x++) if (roots[x] != "") { q[++tail] = roots[x]; seen[roots[x]] = 1 }
      while (head < tail) {
        i = q[++head]
        k = split(dp[i], ds, "|")
        for (j = 1; j <= k; j++) {
          if (ds[j] == "") continue
          split(ds[j], parts, " ")
          c = resolve(parts[1], parts[2])
          if (c != "" && !(c in seen)) { seen[c] = 1; q[++tail] = c }
        }
      }
      for (i in seen) {
        if (!member(nm[i])) continue
        print nm[i] " " vr[i]
        k = split(dp[i], ds, "|")
        for (j = 1; j <= k; j++) {
          if (ds[j] == "") continue
          split(ds[j], parts, " ")
          if (!member(parts[1]) && !index(inert, " " parts[1] " ")) print "UNCLASSIFIED " parts[1] " under " nm[i]
        }
      }
    }
  ' "$1" | LC_ALL=C sort -u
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

root_stack="$(idna_stack Cargo.lock)"
if ! grep -q '^idna_adapter ' <<<"$root_stack"; then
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
    # Versions only: which dependencies are classified is the root's check.
    lock_stack="$(idna_stack "$lock" | grep -v '^UNCLASSIFIED ')"
    if delta="$(diff <(grep -v '^UNCLASSIFIED ' <<<"$root_stack") <(printf '%s\n' "$lock_stack"))"; then
      printf 'OK    %s — builds proxenos-grants on the url/IDNA stack Cargo.lock does\n' "$lock"
    else
      # The command per crate each graph holds exactly one version of, at
      # different versions; anything else (a crate one side lacks, or holds
      # twice) comes down to the backend edge: re-resolve.
      fix="$(awk 'NR == FNR { w[$1] = ($1 in w) ? w[$1] "," $2 : $2; next }
                  { h[$1] = ($1 in h) ? h[$1] "," $2 : $2 }
                  END { for (c in h) if ((c in w) && w[c] != h[c] && w[c] !~ /,/ && h[c] !~ /,/)
                          printf "        cargo update --manifest-path %s -p %s@%s --precise %s\n", m, c, h[c], w[c] }' \
               m="$(dirname "$lock")/Cargo.toml" <(grep -v '^UNCLASSIFIED ' <<<"$root_stack") \
               <(printf '%s\n' "$lock_stack") | LC_ALL=C sort)"
      printf 'FAIL  %s — builds proxenos-grants on a different url/IDNA stack (< Cargo.lock, > this lock):\n%s\n      align it with:\n%s\n' \
        "$lock" "$delta" "${fix:-        cargo metadata --format-version 1 --manifest-path $(dirname "$lock")/Cargo.toml >/dev/null   (re-resolve; the backend edge decides)}"
      failed=1
    fi
  done < <(list_locks)
fi

if [ "$checked" -eq 0 ]; then
  echo "FAIL  found no Cargo.lock to check"
  exit 1
fi
exit "$failed"
