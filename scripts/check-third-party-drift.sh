#!/usr/bin/env bash
# check-third-party-drift.sh — assert every vendored third_party/<crate> tree
# is exactly (the crates.io tarball at its pinned version) + (the committed
# sibling .patch), so the .patch files stay the true diff-of-record and a
# stray edit to a vendored tree cannot ride along unreviewed (each vendor pin
# is a security review — CLAUDE.md "Sandboxing" / ADR 0027).
#
# Needs network (static.crates.io) — CI-run (ci.yml `license` job), invocable
# locally any time; deliberately NOT part of scripts/gate.sh, which stays
# offline.
#
# Rules:
#   - Crates are discovered (every directory under third_party/), so a future
#     vendored crate is covered by construction; its patch is the sibling
#     <name>-*.patch, exactly one.
#   - The pinned version is parsed from the vendored Cargo.toml ([package] is
#     the first `version =` in a cargo-normalized manifest), so a version bump
#     cannot desync this check.
#   - The tarball's .gitignore is dropped before diffing: vendoring drops it,
#     because a vendored .gitignore can hide vendored files from the repo's
#     own git index.
#   - Per-crate ALLOWED EXTRAS are files the vendoring ADDED that have no
#     upstream referent; presence is allowed, content is review-owned:
#       arcbox-vz: LICENSE-APACHE, LICENSE-MIT (the 0.1.6 tarball ships no
#       license texts; added for redistribution hygiene).
#       iroh: LICENSE-APACHE, LICENSE-MIT (the 1.2.0 tarball ships only
#       LICENSE-BSD3; byte-identical copies of the upstream workspace-root
#       texts at tag v1.2.0, commit 17c0612f — the commit the vendored
#       .cargo_vcs_info.json names; added for redistribution hygiene).
#   - Everything else must be byte-identical.
#   - The vendored tree must also be the one in the BUILD: every [[package]]
#     entry of that name in the root Cargo.lock resolves from the path patch
#     (no `source =` line). An exact pin keeps it so (iroh `=1.2.0`); this
#     catches the day a requirement stops matching the vendored version and
#     cargo quietly falls back to crates.io.

set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

allowed_extras() {
  case "$1" in
    arcbox-vz) printf '%s\n' LICENSE-APACHE LICENSE-MIT ;;
    iroh) printf '%s\n' LICENSE-APACHE LICENSE-MIT ;;
    *) ;;
  esac
}

status=0
for dir in "$repo"/third_party/*/; do
  name="$(basename "$dir")"
  version="$(grep -m1 '^version = ' "$dir/Cargo.toml" | sed 's/version = "\(.*\)"/\1/')"

  # The patch must be IN USE. A [patch.crates-io] path entry resolves with no
  # `source =` line in Cargo.lock; a registry-sourced entry means cargo
  # resolved crates.io instead (a requirement the vendored version no longer
  # satisfies — cargo only warns, and parks the path under [[patch.unused]])
  # and the vendored fix is silently out of the build. Offline, so it runs
  # before the fetch.
  sources="$(awk -v want="name = \"$name\"" '
    function flush() { if (hit) print (src == "" ? "path" : src) }
    /^\[/ { flush(); pkg = ($0 == "[[package]]"); hit = 0; src = ""; next }
    pkg && $0 == want { hit = 1 }
    pkg && /^source = / { src = $3 }
    END { flush() }
  ' "$repo/Cargo.lock")"
  if [ -z "$sources" ]; then
    echo "::error::third_party/$name: no [[package]] entry in Cargo.lock — the vendored crate is not in the build" >&2
    status=1
  elif grep -qvx path <<<"$sources"; then
    echo "::error::third_party/$name: Cargo.lock resolves $name from $(grep -vx path <<<"$sources" | head -1) — the [patch.crates-io] path is not in use" >&2
    status=1
  fi

  patches=("$repo"/third_party/"$name"-*.patch)
  if [ "${#patches[@]}" -ne 1 ] || [ ! -f "${patches[0]}" ]; then
    echo "::error::third_party/$name: expected exactly one sibling $name-*.patch" >&2
    status=1
    continue
  fi

  echo "third-party drift: $name $version"
  curl -sSfL "https://static.crates.io/crates/$name/$name-$version.crate" -o "$tmp/$name.crate"
  mkdir -p "$tmp/$name"
  tar -xzf "$tmp/$name.crate" -C "$tmp/$name" --strip-components=1
  (cd "$tmp/$name" && patch -p1 --quiet && rm -f .gitignore) < "${patches[0]}"

  while IFS= read -r extra; do
    [ -n "$extra" ] || continue
    if [ -f "$dir/$extra" ]; then
      cp "$dir/$extra" "$tmp/$name/$extra"
    fi
  done < <(allowed_extras "$name")

  if ! diff -r "$tmp/$name" "$dir"; then
    echo "::error::third_party/$name has drifted from (crates.io $version + ${patches[0]##*/})" >&2
    status=1
  fi
done

if [ "$status" -eq 0 ]; then
  echo "third-party drift: OK — every vendored tree matches pristine+patch"
fi
exit "$status"
