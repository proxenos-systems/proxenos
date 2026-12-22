#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for fetch-appimage-tooling.sh's refusals (owed
# release-readiness t13/121). A real build downloads the right files, so only
# this table sees a refusal fire. It runs a copy of the script beside a
# fixture list, with a fake `curl` first on PATH: no network, and the file
# names come from what the script asks curl for, never from a copy here.
#
# It does not check the committed sums or URLs: only a real fetch can.
#
# Run by hand; panoptest's appimage-tooling-table suite (expect pass) and its
# discriminate-appimage-tooling twin (expect fail) read the counts written
# below with the `declared` parser. A fault before the first row writes no
# counts, which panoptest reads as instrument_error.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/appimage-tooling-test.XXXXXX")" || exit 3
trap 'rm -rf "$tmp"' EXIT
instrument() { echo "INSTRUMENT: $*" >&2; exit 3; }

mkdir "$tmp/bin" "$tmp/scripts" || instrument "no temp dirs"
cp "$here/fetch-appimage-tooling.sh" "$tmp/scripts/" || instrument "no script to test"
SUMS="$tmp/scripts/appimage-tooling.sha256"
# The fake writes "fixture <name>" to the -o path and notes the name. WRONG and
# DOWN name a file to serve one byte longer, or to fail.
cat > "$tmp/bin/curl" <<'EOF'
#!/usr/bin/env bash
while [ "$#" -gt 0 ]; do
  if [ "$1" = -o ]; then out="$2"; shift; fi
  shift
done
name="$(basename "$out")"
echo "$name" >> "$FAKE_NAMES"
[ "$name" != "${DOWN:-}" ] || exit 22
printf 'fixture %s' "$name" > "$out"
[ "$name" != "${WRONG:-}" ] || printf 'x' >> "$out"
EOF
chmod 0755 "$tmp/bin/curl" || instrument "no fake curl"
export PATH="$tmp/bin:$PATH" FAKE_NAMES="$tmp/names"

run=0 failed=0
# row <name> <want: pass, or a substring of the refusal> [<another>]: one call
# into a fresh directory. A refusal must exit non-zero, say each, and leave
# nothing there.
row() {
  local name="$1" want="$2" also="${3:-}" rc=0 why=""
  run=$((run + 1))
  rm -rf "$tmp/out"; mkdir "$tmp/out"
  [ -z "${PLANT:-}" ] || : > "$tmp/out/planted"
  "$BASH" "$tmp/scripts/fetch-appimage-tooling.sh" "$tmp/out" > "$tmp/log" 2>&1 || rc=$?
  if [ "$want" = pass ]; then
    [ "$rc" -eq 0 ] || why="exit $rc"
    for n in "${names[@]}"; do [ -x "$tmp/out/$n" ] || why="$why; $n not installed"; done
  else
    [ "$rc" -ne 0 ] || why="exit 0"
    grep -Fq -- "$want" "$tmp/log" || why="$why; missing: $want"
    [ -z "$also" ] || grep -Fq -- "$also" "$tmp/log" || why="$why; missing: $also"
    [ -n "${PLANT:-}" ] || [ -z "$(ls -A "$tmp/out")" ] || why="$why; files were installed"
  fi
  if [ -z "$why" ]; then printf 'PASS  %s\n' "$name"; return; fi
  failed=$((failed + 1))
  printf 'FAIL  %s (%s)\n' "$name" "$why"
  sed 's/^/    | /' "$tmp/log"
}

# Learn the names from one call; its empty list makes it refuse at the check.
: > "$SUMS"; : > "$FAKE_NAMES"
mkdir "$tmp/out"
"$BASH" "$tmp/scripts/fetch-appimage-tooling.sh" "$tmp/out" > "$tmp/log" 2>&1
names=()
while IFS= read -r n; do names+=("$n"); done < "$FAKE_NAMES"
[ "${#names[@]}" -ge 2 ] || { cat "$tmp/log" >&2; instrument "the script asked curl for ${#names[@]} file(s)"; }
for n in "${names[@]}"; do printf 'fixture %s' "$n" > "$tmp/$n"; done
( cd "$tmp" && sha256sum "${names[@]}" ) | LC_ALL=C sort -k2 > "$SUMS" || instrument "sha256sum failed"
cp "$SUMS" "$tmp/full"

row all-files-match pass
for n in "${names[@]}"; do
  WRONG="$n" row "wrong-byte $n" "  $n" "do not match"
  DOWN="$n" row "download-fails $n" "could not download $n"
done
sed 1d "$tmp/full" > "$SUMS"
row fetched-file-not-in-the-list "do not match"
# As many rows as files, but the first file's row is gone.
sed '1d;2p' "$tmp/full" > "$SUMS"
row one-row-twice-another-missing "do not match"
sed '1s/^/# /' "$tmp/full" > "$SUMS"
row commented-out-row "do not match"
: > "$SUMS"
row empty-list "do not match"
cp "$tmp/full" "$SUMS"
PLANT=1 row output-directory-not-empty "is not an empty directory"

if [ -n "${PANOPTEST_COUNTS_FILE:-}" ]; then
  printf '{"run": %d, "failed": %d}\n' "$run" "$failed" > "$PANOPTEST_COUNTS_FILE" || instrument "counts not written"
fi
echo "test-appimage-tooling: $run rows, $failed failed"
[ "$failed" -eq 0 ]
