#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for ci-cache-report.sh, with a PATH-shimmed `du` and `df`.
# Each row copies the script into its own tree (target/, CARGO_HOME and HOME
# made or left absent per row), so the script's `cd` to its repo root lands
# there. One row per thing the report decides: target/ sized first, before any
# df, and its warning printed before any other line; target/ compared in KiB
# against its mark; a du that prints its total and exits non-zero (an entry it
# could not read) reported as a lower bound that still warns; a du that prints
# no number reported as unreadable, in the table and the low-disk line too,
# never as 0; no read ever fatal (the report goes on to the free-space line); a
# df column that is not a number printed and never computed; and
# CI_CACHE_REPORT_TARGET_ONLY sizing target/ and free space only.
# Registered in panoptest.toml.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/cache-report-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"

# du -sxk <path>: records the path, then prints `<KiB>\t<path>`. The size is
# du_kib.<name> (name = the path's last part), else 1024. A path listed in
# du_fail prints its size and exits 1, as du does past an unreadable entry; one
# listed in du_none prints nothing and exits 1. Every du and df call is also
# logged, in order, to `reads`.
cat >"$tmp/bin/du" <<'EOF'
#!/usr/bin/env bash
[ "$1" = -sxk ] || { echo "du $*" >>"$FAKE/unexpected"; exit 99; }
echo "$2" >>"$FAKE/du_log"
echo "du $(basename "$2")" >>"$FAKE/reads"
if grep -qxF -- "$2" "$FAKE/du_none" 2>/dev/null; then exit 1; fi
kib="$(cat "$FAKE/du_kib.$(basename "$2")" 2>/dev/null || echo 1024)"
printf '%s\t%s\n' "$kib" "$2"
if grep -qxF -- "$2" "$FAKE/du_fail" 2>/dev/null; then exit 1; fi
exit 0
EOF
# df -h . prints a marker line; df -Pk . prints df_pk, else 400 GiB free.
cat >"$tmp/bin/df" <<'EOF'
#!/usr/bin/env bash
echo "df $*" >>"$FAKE/reads"
case "$*" in
  '-h .') echo 'fake df -h' ;;
  '-Pk .')
    if [ -e "$FAKE/df_pk" ]; then cat "$FAKE/df_pk"; else
      printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/fake 1000000000 580572160 419430400 59%% /\n'
    fi ;;
  *) echo "df $*" >>"$FAKE/unexpected"; exit 99 ;;
esac
EOF
chmod +x "$tmp/bin/du" "$tmp/bin/df"

fails=0
GIB=1048576
# A row's tree: repo/scripts/ci-cache-report.sh, repo/target, home, cargo.
tree() {
  mkdir -p "$tmp/$1/repo/scripts" "$tmp/$1/repo/target" "$tmp/$1/home" "$tmp/$1/cargo"
  cp "$here/ci-cache-report.sh" "$tmp/$1/repo/scripts/"
}
put() { printf '%b' "$3" >"$tmp/$1/$2"; }
# row <name> <needle>...: the report must exit 0 and call nothing the fakes
# do not know. A needle `none:TEXT` must appear on no line; `before:A|B` needs
# a line holding A before the first line holding B; `du:P1 P2 …` is the exact
# list of paths du was asked to size, in order (names only: the last part);
# `first:TEXT` is the first du or df call, as `reads` logs it.
# `target_only` in the row's dir sets CI_CACHE_REPORT_TARGET_ONLY=1.
row() {
  local name="$1"; shift
  local dir="$tmp/$name" out status needle verdict=PASS a b la lb only=""
  [ -e "$dir/target_only" ] && only=1
  PATH="$tmp/bin:$PATH" FAKE="$dir" HOME="$dir/home" CARGO_HOME="$dir/cargo" CI_CACHE_REPORT_TARGET_ONLY="$only" \
    bash "$dir/repo/scripts/ci-cache-report.sh" >"$dir/out" 2>&1
  status=$?
  out="$(cat "$dir/out")"
  if [ -e "$dir/unexpected" ]; then verdict="FAIL (unexpected call: $(head -n 1 "$dir/unexpected"))"
  elif [ "$status" -ne 0 ]; then verdict="FAIL (exit $status, expected 0)"
  fi
  if [ "$verdict" = PASS ]; then
    for needle in "$@"; do
      case "$needle" in
        none:*)
          if grep -Fq -- "${needle#none:}" <<<"$out"; then verdict="FAIL (present, must not be: ${needle#none:})"; break; fi ;;
        before:*)
          a="${needle#before:}"; b="${a#*|}"; a="${a%%|*}"
          la="$(grep -nF -- "$a" <<<"$out" | head -n 1 | cut -d: -f1)"
          lb="$(grep -nF -- "$b" <<<"$out" | head -n 1 | cut -d: -f1)"
          if [ -z "$la" ] || [ -z "$lb" ] || [ "$la" -ge "$lb" ]; then verdict="FAIL (not before: '$a' then '$b')"; break; fi ;;
        du:*)
          if [ "$(xargs -n 1 basename <"$dir/du_log" 2>/dev/null | tr '\n' ' ')" != "${needle#du:} " ]; then
            verdict="FAIL (du sized '$(xargs -n 1 basename <"$dir/du_log" 2>/dev/null | tr '\n' ' ')', expected '${needle#du:} ')"; break
          fi ;;
        first:*)
          if [ "$(head -n 1 "$dir/reads" 2>/dev/null)" != "${needle#first:}" ]; then
            verdict="FAIL (first read '$(head -n 1 "$dir/reads" 2>/dev/null)', expected '${needle#first:}')"; break
          fi ;;
        *) grep -Fq -- "$needle" <<<"$out" || { verdict="FAIL (missing: $needle)"; break; } ;;
      esac
    done
  fi
  printf '%s  %s\n' "$verdict" "$name"
  if [ "$verdict" != PASS ]; then fails=$((fails + 1)); while IFS= read -r l; do printf '    | %s\n' "$l"; done <<<"$out"; fi
}

# Every read works: target/ over its 100 GiB mark warns, every cache is listed
# with the total, and free space is read.
tree full
put full du_kib.target "$((200 * GIB))"
row full 'target/: 200.0 GiB (warn above 100 GiB)' '::warning title=CI target/ large::target/ is 200.0 GiB' \
  'build caches' 'TOTAL' 'free: 400 GiB (warn below 6 GiB)' 'none:unreadable' 'none:at least' 'none:CI cache disk low'

# target/ is sized before any df, and its warning printed before any other line.
tree target-first
put target-first du_kib.target "$((200 * GIB))"
row target-first 'first:du target' 'before:::warning title=CI target/ large|== filesystem ==' \
  'before:::warning title=CI target/ large|== build caches ==' 'du:target cargo'

# Compared in KiB: one KiB over the mark warns (100.0 GiB shown), the mark
# itself does not.
tree target-over-by-a-kib
put target-over-by-a-kib du_kib.target "$((100 * GIB + 1))"
row target-over-by-a-kib 'target/: 100.0 GiB (warn above 100 GiB)' '::warning title=CI target/ large::target/ is 100.0 GiB'

tree target-at-mark
put target-at-mark du_kib.target "$((100 * GIB))"
row target-at-mark 'target/: 100.0 GiB (warn above 100 GiB)' 'none:CI target/ large'

# target/'s du prints its total and exits non-zero (an entry it could not
# read): the total is a lower bound and still warns.
tree target-partial
put target-partial du_kib.target "$((150 * GIB))"
printf '%s\n' target >"$tmp/target-partial/du_fail"
row target-partial 'target/: at least 150.0 GiB, some entries unreadable (warn above 100 GiB)' \
  '::warning title=CI target/ large::target/ is at least 150.0 GiB' "$(printf '  %-64s %8s MiB (at least)' target "$((150 * 1024))")" \
  'TOTAL' '(at least: a read failed)' 'free: 400 GiB' 'none:target/: unreadable'

# Another cache's du exits non-zero after printing its total: counted, marked.
tree du-partial
printf '%s\n' "$tmp/du-partial/cargo" >"$tmp/du-partial/du_fail"
row du-partial "$(printf '  %-64s %8s MiB (at least)' "$tmp/du-partial/cargo" 1)" \
  "$(printf '  %-64s %8s MiB (at least: a read failed)' TOTAL 2)" 'free: 400 GiB' 'none:unreadable'

# A du that prints no number (here CARGO_HOME's) is reported, adds nothing and
# marks the total; the report still reaches the free-space line.
tree du-fails
put du-fails du_kib.target "$((200 * GIB))"
printf '%s\n' "$tmp/du-fails/cargo" >"$tmp/du-fails/du_none"
row du-fails "$(printf '  %-64s %8s' "$tmp/du-fails/cargo" unreadable)" \
  "$(printf '  %-64s %8s MiB (at least: a read failed)' TOTAL "$((200 * 1024))")" \
  'free: 400 GiB' '::warning title=CI target/ large'

# target/'s own du printing no number: unreadable in its line and in the
# table, never 0 MiB; nothing else stops.
tree target-unreadable
printf '%s\n' target >"$tmp/target-unreadable/du_none"
row target-unreadable 'target/: unreadable (du printed no size)' "$(printf '  %-64s %8s' target unreadable)" \
  'TOTAL' 'free: 400 GiB' 'none:CI target/ large' 'none:0 MiB'

tree target-absent
rmdir "$tmp/target-absent/repo/target"
row target-absent 'target/: absent' 'free: 400 GiB' 'du:cargo'

# A df column that is not a number is printed as read, never computed.
tree df-not-a-number
put df-not-a-number df_pk 'Filesystem 1024-blocks Used Available Capacity Mounted on\nC: Data 1000 - - - /c\n'
row df-not-a-number "free: not a number in df's output ('-')" 'target/:' 'TOTAL' 'none:CI cache disk low'

# Low free space warns.
tree free-low
put free-low df_pk 'Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/fake 1000000000 995000000 5000000 99% /\n'
row free-low 'free: 4 GiB (warn below 6 GiB)' '::warning title=CI cache disk low::4 GiB free on the runner; build caches total 0 GiB'

# The Windows lanes' knob: target/ and free space only, no other du.
tree target-only
put target-only target_only ''
put target-only du_kib.target "$((3 * GIB))"
put target-only df_pk 'Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/fake 1000000000 995000000 5000000 99% /\n'
row target-only 'target/:' 'free: 4 GiB' 'du:target' 'none:== build caches ==' 'none:TOTAL' \
  'target/ is 3.0 GiB (no other cache is sized on this lane)'

# With the knob, an unreadable target/ is named so in the low-disk line, never
# "0 GiB".
tree target-only-unreadable
put target-only-unreadable target_only ''
printf '%s\n' target >"$tmp/target-only-unreadable/du_none"
put target-only-unreadable df_pk 'Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/fake 1000000000 995000000 5000000 99% /\n'
row target-only-unreadable 'target/ is unreadable (no other cache is sized on this lane)' 'none:0 GiB (no other'

if [ "$fails" -ne 0 ]; then echo "test-ci-cache-report: $fails row(s) FAILED"; exit 1; fi
echo 'test-ci-cache-report: every row PASSED'
