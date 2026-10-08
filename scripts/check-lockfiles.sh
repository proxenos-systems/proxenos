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
#     in both gets whichever entry Dependabot reads. An item must be an exact
#     directory or, under `directories:`, "<dir>/*" (the directories directly
#     under <dir>); one that covers no lock is stale. The file is not parsed
#     as YAML: EVERY line must be one of the forms dependabot_cargo_items
#     knows, or it FAILs. A new Dependabot option therefore means extending
#     that list first, on purpose: some (target-branch, exclude-paths) change
#     which locks an entry covers or whether its ignore applies.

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

# The cargo entries of dependabot.yml, one record per line:
#   ITEM <n> <line> exact <dir>      the n-th cargo entry (from 1; <line> is
#   ITEM <n> <line> children <dir>   where it starts) names <dir>, or <dir>/*
#   BAD  <n> <line> <what>           line <line> is not a form listed here
# Not a YAML parser but a whitelist: every line of the file must be blank, a
# comment, or one of the forms below, at exactly its indentation; anything
# else is BAD, never skipped and never guessed at. A value is ONE token after
# a blank: double-quoted, single-quoted or bare, with no quote, "#",
# backslash or blank inside, then at most a comment.
#   version: 2 / updates:
#   "  - package-ecosystem: V" starts an entry; its keys at four spaces:
#     directory: V · directories: (then "      - V" items) · schedule: (then
#     "      interval: V") · open-pull-requests-limit: N · ignore: (then
#     "      - dependency-name: V") · groups: (then "      NAME:", whose
#     "        applies-to: V" and "        patterns:" with "          - V")
dependabot_cargo_items() {
  # q is the single quote, passed in: the program text sits in single quotes.
  awk -v q="'" '
    function token(s,   m) {
      if (s !~ /^[ \t]/) return ""
      sub(/^[ \t]+/, "", s)
      if (match(s, /^"[^"#\\ \t]+"/) || match(s, "^" q "[^\"#\\\\" q " \t]+" q)) {
        m = substr(s, 2, RLENGTH - 2)
      } else if (match(s, /^[^"#\\ \t]+/) && !index(substr(s, 1, RLENGTH), q)) {
        m = substr(s, 1, RLENGTH)
      } else return ""
      return (substr(s, RLENGTH + 1) ~ /^([ \t]+#.*)?[ \t]*$/) ? m : ""
    }
    function val(prefix) { return (index($0, prefix) == 1) ? token(substr($0, length(prefix) + 1)) : "" }
    function key(prefix) { return index($0, prefix) == 1 && substr($0, length(prefix) + 1) ~ /^([ \t]+#.*)?[ \t]*$/ }
    function bad(what) { print "BAD", n + 0, NR, what }
    function item(v, globs) {
      if (v !~ /^\// || v ~ /\/\/|\/\.\.?(\/|$)/ || (v ~ /\/$/ && v != "/"))
        bad("a directory that is not written canonically (absolute, no //, ./, ../ or trailing /)")
      else if (v ~ /^\/[^*?[]*$/) print "ITEM", n, at, "exact", v
      else if (globs && v ~ /^\/([^*?[]*\/)?\*$/) print "ITEM", n, at, "children", substr(v, 1, length(v) - 2)
      else bad(globs ? "an item that is neither an exact directory nor <dir>/*" : "a glob under directory: (Dependabot reads globs only under directories:)")
    }
    { sub(/\r$/, "") }
    /^[ \t]*(#.*)?$/ { next }
    /^version:/ { if (updates || val("version:") != "2") bad("a version line other than version: 2 before updates:"); next }
    /^updates:/ { if (!key("updates:")) bad("an updates: line with a value"); updates = 1; next }
    !updates || /^[^ ]/ { bad("a top-level line this check does not know"); next }
    /^  - / {
      cargo = 0; block = ""; v = val("  - package-ecosystem:")
      if (v == "") { bad("an entry that does not start with a readable package-ecosystem"); next }
      if (v == "cargo") { cargo = 1; n++; at = NR }
      next
    }
    /^    [^ ]/ {
      block = ""
      if ((v = val("    directory:")) != "") { if (cargo) item(v, 0); next }
      if (key("    directories:")) { block = "dirs"; next }
      if (key("    schedule:")) { block = "schedule"; next }
      if (val("    open-pull-requests-limit:") ~ /^[0-9]+$/) next
      if (key("    ignore:")) { block = "ignore"; next }
      if (key("    groups:")) { block = "groups"; next }
    }
    /^      [^ ]/ {
      if (block == "dirs" && (v = val("      -")) != "") { if (cargo) item(v, 1); next }
      if (block == "schedule" && val("      interval:") != "") next
      if (block == "ignore" && val("      - dependency-name:") != "") next
      if ((block == "groups" || block == "group" || block == "patterns") && $0 ~ /^      [a-z0-9-]+:([ \t]+#.*)?[ \t]*$/) { block = "group"; next }
    }
    /^        [^ ]/ {
      if ((block == "group" || block == "patterns") && val("        applies-to:") != "") { block = "group"; next }
      if ((block == "group" || block == "patterns") && key("        patterns:")) { block = "patterns"; next }
    }
    /^          [^ ]/ { if (block == "patterns" && val("          -") != "") next }
    { bad("a line this check does not know") }
  ' .github/dependabot.yml
}

# Does an item of <kind> exact|children and <base> cover directory $1? A
# dot-directory under a children item is neither covered nor uncovered here:
# the dependabot check refuses it before asking.
covers() {
  case "$2" in
    exact) [ "$1" = "$3" ] ;;
    children)
      case "$1" in "$3"/?*) ;; *) return 1 ;; esac
      local rest="${1#"$3"/}"
      [[ $rest != */* ]] ;;
    *) return 1 ;;
  esac
}

list_locks() {
  if [ -e .git ]; then
    git ls-files '*Cargo.lock'
  else
    find . -name Cargo.lock -not -path '*/target/*' | sed 's|^\./||' | LC_ALL=C sort
  fi
}

# Listed once: in a tree without .git, list_locks is a walk of the whole tree.
all_locks="$(list_locks)"

failed=0
checked=0
while IFS= read -r lock; do
  [ -n "$lock" ] || continue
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
done <<<"$all_locks"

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
    [ -n "$lock" ] || continue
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
  done <<<"$all_locks"
fi

if [ ! -f .github/dependabot.yml ]; then
  echo "FAIL  .github/dependabot.yml — missing: every lock must be in one of its cargo entries"
  failed=1
elif ! records="$(dependabot_cargo_items 2>"$errf")"; then
  printf 'FAIL  .github/dependabot.yml — the reader (dependabot_cargo_items) failed, so nothing below was checked:\n%s\n' "$(head -8 "$errf")"
  failed=1
else
  dfailed=0
  bad=0
  items=""
  while read -r rec n at rest; do
    case "$rec" in
      ITEM) items+="$n $at $rest"$'\n' ;;
      BAD)  printf 'FAIL  .github/dependabot.yml — line %s: %s (the forms this check reads: dependabot_cargo_items in %s)\n' "$at" "$rest" "$0"
            bad=1; dfailed=1 ;;
    esac
  done <<<"$records"
  # Each lock's directory as dependabot.yml spells it ("/" for the root).
  lock_dirs="$(while IFS= read -r lock; do
                 [ -n "$lock" ] || continue
                 d="/$(dirname "$lock")"; [ "$d" = /. ] && d=/; echo "$d"
               done <<<"$all_locks")"
  while IFS= read -r d; do
    [ -n "$d" ] || continue
    lock="${d#/}/Cargo.lock"; [ "$d" = / ] && lock=Cargo.lock
    # Whether Dependabot's `*` reaches a dot-directory is not pinned here, so
    # a lock that only a children item could reach that way is refused.
    dotted="$(while read -r n at kind base; do
                [ "$kind" = children ] && [ "${d%/*}" = "$base" ] && [[ ${d##*/} == .* ]] && echo "$n $at $base"
              done <<<"$items" | head -1)"
    if [ -n "$dotted" ]; then
      read -r n at base <<<"$dotted"
      printf 'FAIL  %s — sits in a dot-directory that cargo entry %s (line %s)'"'"'s %s/* may or may not reach; move the lock, or list the directories under %s one by one\n' "$lock" "$n" "$at" "$base" "${base:-/}"
      dfailed=1
      continue
    fi
    entries="$(while read -r n _ kind base; do
                 covers "$d" "$kind" "$base" && echo "$n"
               done <<<"$items" | LC_ALL=C sort -u | wc -l | tr -d ' ')"
    case "$entries" in
      1) ;;
      0) if [ "$bad" -eq 1 ]; then
           printf 'FAIL  %s — in no cargo entry this check could read (it may sit under an unreadable line above; fix that first)\n' "$lock"
         else
           printf 'FAIL  %s — in neither cargo entry of .github/dependabot.yml: add %s to the one its comments say it belongs in\n' "$lock" "$d"
         fi
         dfailed=1 ;;
      *) printf 'FAIL  %s — %s is in %s cargo entries of .github/dependabot.yml; it belongs in exactly one\n' "$lock" "$d" "$entries"
         dfailed=1 ;;
    esac
  done <<<"$lock_dirs"
  while read -r n at kind base; do
    [ -n "$kind" ] || continue
    hit=0
    while IFS= read -r d; do
      [ -n "$d" ] && covers "$d" "$kind" "$base" && { hit=1; break; }
    done <<<"$lock_dirs"
    if [ "$hit" -eq 0 ]; then
      [ "$kind" = children ] && base="$base/*"
      printf 'FAIL  .github/dependabot.yml — cargo entry %s (line %s) names %s, which covers no checked-in Cargo.lock\n' "$n" "$at" "$base"
      dfailed=1
    fi
  done <<<"$items"
  if [ "$dfailed" -eq 0 ]; then
    printf 'OK    .github/dependabot.yml — each of the %s locks is in exactly one cargo entry\n' "$(grep -c . <<<"$lock_dirs")"
  else
    failed=1
  fi
fi

if [ "$checked" -eq 0 ]; then
  echo "FAIL  found no Cargo.lock to check"
  exit 1
fi
exit "$failed"
