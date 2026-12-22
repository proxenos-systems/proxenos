#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for install-bun.sh's refusals (owed release-readiness t9/36).
# A real install downloads the right zip, so only this table sees a refusal
# fire. It runs a copy of the script beside a fixture version and list, with a
# fake curl, unzip and uname first on PATH: no network, no bun.
#
# It does not check the committed sums: only a real install can.
#
# Run by hand; panoptest's install-bun-table suite (expect pass) and its
# discriminate-install-bun twin (expect fail) read the counts written below
# with the `declared` parser. A fault before the first row writes no counts,
# which panoptest reads as instrument_error.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/install-bun-test.XXXXXX")" || exit 3
trap 'rm -rf "$tmp"' EXIT
instrument() { echo "INSTRUMENT: $*" >&2; exit 3; }

mkdir "$tmp/bin" "$tmp/scripts" || instrument "no temp dirs"
cp "$here/install-bun.sh" "$tmp/scripts/" || instrument "no script to test"
echo 9.8.7 > "$tmp/.bun-version" || instrument "no version file"
SUMS="$tmp/.bun-version.sha256"
# Each fake notes its call. curl writes "fixture <name>" to the -o path; WRONG
# serves one byte more, DOWN fails. unzip makes the directory bun's zip holds.
cat > "$tmp/bin/curl" <<'EOF'
#!/usr/bin/env bash
while [ "$#" -gt 0 ]; do
  if [ "$1" = -o ]; then out="$2"; shift; fi
  url="$1"; shift
done
echo "curl $url" >> "$CALLS"
[ -z "${DOWN:-}" ] || exit 22
printf 'fixture %s' "$(basename "$out")" > "$out"
[ -z "${WRONG:-}" ] || printf 'x' >> "$out"
EOF
cat > "$tmp/bin/unzip" <<'EOF'
#!/usr/bin/env bash
while [ "$#" -gt 0 ]; do
  case "$1" in *.zip) zip="$1" ;; -d) dir="$2"; shift ;; esac
  shift
done
echo "unzip $(basename "$zip")" >> "$CALLS"
mkdir "$dir/$(basename "$zip" .zip)" && echo bun > "$dir/$(basename "$zip" .zip)/bun"
EOF
cat > "$tmp/bin/uname" <<'EOF'
#!/usr/bin/env bash
if [ "$1" = -s ]; then echo "${ON%-*}"; else echo "${ON#*-}"; fi
EOF
chmod 0755 "$tmp/bin/"* || instrument "no fakes"
export PATH="$tmp/bin:$PATH" CALLS="$tmp/calls"

run=0 failed=0
# row <name> <platform> <want: pass, or a substring of the refusal>: one call
# into a fresh directory. A refusal must exit non-zero, say it, unzip nothing
# and leave nothing there.
row() {
  local name="$1" on="$2" want="$3" rc=0 why=""
  run=$((run + 1))
  rm -rf "$tmp/out"; mkdir "$tmp/out"; : > "$CALLS"
  [ -z "${PLANT:-}" ] || : > "$tmp/out/planted"
  ON="$on" "$BASH" "$tmp/scripts/install-bun.sh" "$tmp/out" > "$tmp/log" 2>&1 || rc=$?
  if [ "$want" = pass ]; then
    [ "$rc" -eq 0 ] || why="exit $rc"
    [ -x "$tmp/out/bun" ] || why="$why; bun not installed"
    [ -x "$tmp/out/bunx" ] || why="$why; bunx not installed"
    grep -q '^curl https://.*/bun-v9\.8\.7/' "$CALLS" || why="$why; not the pinned version's URL"
  else
    [ "$rc" -ne 0 ] || why="exit 0"
    grep -Fq -- "$want" "$tmp/log" || why="$why; missing: $want"
    ! grep -q '^unzip' "$CALLS" || why="$why; unzipped"
    [ -n "${PLANT:-}" ] || [ -z "$(ls -A "$tmp/out")" ] || why="$why; files were installed"
  fi
  if [ -z "$why" ]; then printf 'PASS  %s\n' "$name"; return; fi
  failed=$((failed + 1))
  printf 'FAIL  %s (%s)\n' "$name" "$why"
  sed 's/^/    | /' "$tmp/log" "$CALLS"
}

for n in bun-darwin-aarch64.zip bun-linux-x64.zip; do printf 'fixture %s' "$n" > "$tmp/$n"; done
( cd "$tmp" && shasum -a 256 bun-darwin-aarch64.zip bun-linux-x64.zip ) > "$tmp/full" || instrument "shasum failed"
[ "$(wc -l < "$tmp/full")" -eq 2 ] || instrument "the fixture list has not two lines"

for on in Darwin-arm64 Linux-x86_64; do
  cp "$tmp/full" "$SUMS"
  row "matches $on" "$on" pass
  WRONG=1 row "wrong-byte $on" "$on" "is not a line of"
  DOWN=1 row "download-fails $on" "$on" "could not download"
  sed 's/^/# /' "$tmp/full" > "$SUMS"
  row "commented-out-list $on" "$on" "is not a line of"
  # Each file's sum under the other's name.
  sed -e 's/darwin-aarch64/X/' -e 's/linux-x64/darwin-aarch64/' -e 's/bun-X/bun-linux-x64/' "$tmp/full" > "$SUMS"
  row "sums-swapped $on" "$on" "is not a line of"
  : > "$SUMS"
  row "empty-list $on" "$on" "is not a line of"
done
cp "$tmp/full" "$SUMS"
row unlisted-machine Linux-aarch64 "no bun is pinned for Linux-aarch64"
row unlisted-system FreeBSD-x86_64 "no bun is pinned for FreeBSD-x86_64"
PLANT=1 row output-directory-not-empty Linux-x86_64 "is not an empty directory"

if [ -n "${PANOPTEST_COUNTS_FILE:-}" ]; then
  printf '{"run": %d, "failed": %d}\n' "$run" "$failed" > "$PANOPTEST_COUNTS_FILE" || instrument "counts not written"
fi
echo "test-install-bun: $run rows, $failed failed"
[ "$failed" -eq 0 ]
