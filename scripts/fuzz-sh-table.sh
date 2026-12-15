#!/usr/bin/env bash
# The table over scripts/fuzz.sh's OWN logic (gortyn/3.1 review, C24/C25/
# C26/C28/C37): the exit-status-before-seed-count ordering, libFuzzer's
# seed-count rules, the cargo-fuzz pin, the libfuzzer-sys license quote and
# the explore time bounds — each a row that discriminates the pre-fix script
# (the C24 crash-on-probe row read INSTRUMENT; the C25 corpus row counted
# five where libFuzzer counts three; the bound rows admitted 0 and 1800) — plus
# a target's seed archive (owed t8/07): fuzz.sh's extraction and
# scripts/fuzz-seed-archive.py, the committed zips included. Every fuzz.sh
# row also checks the counts file the fuzz suites' declared parser reads:
# its exact JSON on a run that measured, none on a usage or INSTRUMENT exit.
#
# No toolchain is touched: a fake `cargo`, `rustup` and `mktemp` on PATH answer the
# script's calls from FAKE_* variables (a file mktemp passes through to the
# real one unless FAKE_MKTEMP_FILE_FAILS_AT names its ordinal; the fake's own
# comment below), and FUZZ_ROOT points the script at a
# scratch tree holding both stub packages (manifest, lock, corpus); the fake
# cargo checks each call names the package its target belongs to. One line per row,
# PASS/FAIL; exit 1 if any row failed. Registered as panoptest's
# `fuzz-sh-table` suite (the first member of the `fuzz-replay` gate) and run
# by ci.yml's `fuzz` job before the replays.
set -uo pipefail
cd "$(dirname "$0")/.."

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
FAKE_REAL_MKTEMP="$(command -v mktemp)"
export FAKE_REAL_MKTEMP
B="$T/crates/proxenos-ssh-agent-broker/fuzz"
M="$T/crates/proxenos-mesh-cert/fuzz"
mkdir -p "$T/bin" "$B" "$M"

cat >"$T/bin/rustup" <<'EOF'
#!/usr/bin/env bash
[ "$#" -eq 4 ] && [ "$1" = run ] && [ "$2" = "$FAKE_EXPECT_NIGHTLY" ] \
  && [ "$3" = rustc ] && [ "$4" = -V ] || exit 99
exit 0
EOF
cat >"$T/bin/cargo" <<'EOF'
#!/usr/bin/env bash
# `cargo [+toolchain] <sub> ...` — the four calls scripts/fuzz.sh makes.
bad_call() { echo "fake cargo: unexpected arguments or toolchain" >&2; exit 99; }
check_args() {
  [ "$#" -eq "${#expected[@]}" ] || bad_call
  for want in "${expected[@]}"; do
    [ "$1" = "$want" ] || bad_call
    shift
  done
}
toolchain=""
case "${1:-}" in +*) toolchain="$1"; shift ;; esac
case "${1:-} ${2:-}" in
  "fuzz --version")
    [ "$#" -eq 2 ] && [ -z "$toolchain" ] || bad_call
    echo "cargo-fuzz ${FAKE_CARGO_FUZZ:-0.13.2}" ;;
  metadata\ *)
    [ "$toolchain" = "+$FAKE_EXPECT_NIGHTLY" ] || bad_call
    # `preflight` checks both packages; a replay or explore checks only its
    # target's package.
    case "$FAKE_EXPECT_MODE:${3:-}" in
      preflight:"$FAKE_BROKER/Cargo.toml"|preflight:"$FAKE_MESH_CERT/Cargo.toml") ;;
      replay:"$FAKE_EXPECT_DIR/Cargo.toml"|explore:"$FAKE_EXPECT_DIR/Cargo.toml") ;;
      *) bad_call ;;
    esac
    expected=(metadata --manifest-path "$3" --locked --format-version 1)
    check_args "$@"
    printf '{"packages":[{"name":"libfuzzer-sys","license":"%s"}]}\n' "${FAKE_LICENSE:-(MIT OR Apache-2.0) AND NCSA}" ;;
  "fuzz run")
    [ "$toolchain" = "+$FAKE_EXPECT_NIGHTLY" ] || bad_call
    expected=(fuzz run --fuzz-dir "$FAKE_EXPECT_DIR" "$FAKE_EXPECT_TARGET")
    # A target with a seed archive: its corpus dir, then the extraction, which
    # must hold the archive's entry while the run lasts.
    if [ -n "${FAKE_EXPECT_ENTRY:-}" ]; then
      [ -f "${7:-}/$FAKE_EXPECT_ENTRY" ] || bad_call
      expected+=("$FAKE_EXPECT_DIR/corpus/$FAKE_EXPECT_TARGET" "$7")
    fi
    expected+=(--)
    case "$FAKE_EXPECT_MODE" in
      replay) expected+=(-runs=0 -timeout=30) ;;
      explore) expected+=("-max_total_time=$FAKE_EXPECT_SECONDS" -timeout=60) ;;
      *) bad_call ;;
    esac
    check_args "$@"
    [ -n "${FAKE_TRANSCRIPT:-}" ] && printf '%s\n' "$FAKE_TRANSCRIPT"
    exit "${FAKE_EXIT:-0}" ;;
  *) echo "fake cargo: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
# mktemp, in two roles. `mktemp -d` (fuzz.sh's extraction dir) records the
# path, so a row can check it is gone on any exit path, or fails on request.
# A file mktemp passes through, unless FAKE_MKTEMP_FILE_FAILS_AT names its
# ordinal in the run (counted per row): a new file mktemp in fuzz.sh shifts
# the ordinals the no-metadata-file and no-log-file rows name.
cat >"$T/bin/mktemp" <<'EOF'
#!/usr/bin/env bash
if [ "${1:-}" != -d ]; then
  # FAKE_MKTEMP_FILE_FAILS_AT=N: the Nth file (not dir) mktemp of the run
  # fails and prints nothing, counted in FAKE_MKTEMP_FILE_CALLS.
  if [ -n "${FAKE_MKTEMP_FILE_FAILS_AT:-}" ]; then
    n=$(( $(cat "$FAKE_MKTEMP_FILE_CALLS" 2>/dev/null || echo 0) + 1 ))
    echo "$n" >"$FAKE_MKTEMP_FILE_CALLS"
    [ "$n" -ne "$FAKE_MKTEMP_FILE_FAILS_AT" ] || exit 1
  fi
  exec "$FAKE_REAL_MKTEMP" "$@"
fi
[ -z "${FAKE_MKTEMP_D_FAILS:-}" ] || exit 1
[ -z "${FAKE_MKTEMP_D_PRINTS_NOTHING:-}" ] || exit 0
dir="$("$FAKE_REAL_MKTEMP" -d)" || exit 1
printf '%s\n' "$dir" >"$FAKE_EXTRACTION_RECORD"
printf '%s\n' "$dir"
EOF
chmod +x "$T/bin/rustup" "$T/bin/cargo" "$T/bin/mktemp"

# The stub package: the manifest quotes the declared license; the lock exists.
manifest() {
  printf '# libfuzzer-sys: %s\n[package]\nname = "stub"\n' "$1" >"$2/Cargo.toml"
}
manifest "(MIT OR Apache-2.0) AND NCSA" "$B"
manifest "(MIT OR Apache-2.0) AND NCSA" "$M"
: >"$B/Cargo.lock"
: >"$M/Cargo.lock"

# The corpus libFuzzer counts as THREE (one, sub/two, sub/link) and
# `find -type f` counted as five (empty, .hidden/three, .keep in; link out).
corpus() {
  rm -rf "$B/corpus"
  mkdir -p "$B/corpus/framing/sub" "$B/corpus/framing/.hidden"
  printf 'seed1' >"$B/corpus/framing/one"
  printf 'seed2' >"$B/corpus/framing/sub/two"
  ln -s ../one "$B/corpus/framing/sub/link"
  : >"$B/corpus/framing/empty"
  : >"$B/corpus/framing/.keep"
  printf 'seed3' >"$B/corpus/framing/.hidden/three"
}
corpus

SEED_LINE='INFO: seed corpus: files: 3 min: 5b max: 5b total: 15b rss: 40Mb'
CRASH_TRANSCRIPT=$'==1== ERROR: libFuzzer: deadly signal\nSUMMARY: libFuzzer: deadly signal\nMS: 0 ; base unit: 0000000000000000000000000000000000000000\nartifact_prefix=\'fuzz/artifacts/framing/\'; Test unit written to fuzz/artifacts/framing/crash-da39a3ee5e6b4b0d3255bfef95601890afd80709'
SLOW_TRANSCRIPT=$'Slowest unit: 12 s:\nartifact_prefix=\'fuzz/artifacts/tbs/\'; Test unit written to fuzz/artifacts/tbs/slow-unit-da39a3ee5e6b4b0d3255bfef95601890afd80709'
BUILD_ERROR=$'error[E0425]: cannot find value `nope` in this scope\nError: failed to build fuzz script'

fails=0
nightly="$(sed -n 's/^NIGHTLY=//p' scripts/fuzz.sh)"
# row <name> <expected exit> <stdout must match (regex, or "")> <stdout must NOT match (regex, or "")> -- <fuzz.sh args>
# Every row also checks the counts file panoptest's declared parser reads:
# exactly WANT_COUNTS when the row sets it, else none (a usage or INSTRUMENT
# exit). NO_COUNTS=1 runs with PANOPTEST_COUNTS_FILE empty, as CI does;
# COUNTS_AT points it somewhere else.
COUNTS="$T/counts.json"
row() {
  local name="$1" want="$2" must="$3" mustnot="$4"
  shift 5
  local out got cf="${COUNTS_AT:-$COUNTS}" got_counts=""
  [ -z "${NO_COUNTS:-}" ] || cf=""
  rm -f "$COUNTS"
  out="$(PATH="$T/bin:$PATH" FUZZ_ROOT="$T" FAKE_BROKER="$B" FAKE_MESH_CERT="$M" \
    FAKE_EXPECT_DIR="${FAKE_EXPECT_DIR:-$B}" \
    FAKE_EXPECT_NIGHTLY="$nightly" FAKE_EXPECT_MODE="${1:-}" \
    FAKE_EXPECT_TARGET="${2:-}" FAKE_EXPECT_SECONDS="${3:-}" \
    PANOPTEST_COUNTS_FILE="$cf" \
    "${FUZZ_SH:-scripts/fuzz.sh}" "$@" 2>&1)"
  got=$?
  [ ! -e "$COUNTS" ] || got_counts="$(cat "$COUNTS")"
  local verdict=PASS
  [ "$got" = "$want" ] || verdict="FAIL (exit $got, want $want)"
  if [ -n "$must" ] && ! grep -qE -- "$must" <<<"$out"; then verdict="FAIL (stdout lacks /$must/)"; fi
  if [ -n "$mustnot" ] && grep -qE -- "$mustnot" <<<"$out"; then verdict="FAIL (stdout has /$mustnot/)"; fi
  [ "$got_counts" = "${WANT_COUNTS:-}" ] || verdict="FAIL (counts '$got_counts', want '${WANT_COUNTS:-}')"
  echo "$verdict  $name"
  if [ "$verdict" != PASS ]; then fails=$((fails + 1)); printf '%s\n' "$out" | sed 's/^/    | /'; fi
}

# preflight: the pins and the license quote
WANT_COUNTS='{"run": 2, "failed": 0}' \
  row preflight-clean 0 '^preflight: nightly-[0-9-]+, cargo-fuzz 0\.13\.2, ' 'INSTRUMENT' -- preflight
NO_COUNTS=1 row preflight-clean-without-a-counts-file 0 '^preflight: nightly-' 'INSTRUMENT' -- preflight
COUNTS_AT="$T/no-such-dir/counts.json" \
  row preflight-unwritable-counts-is-instrument 3 '^INSTRUMENT: could not write the counts' '' -- preflight
FAKE_CARGO_FUZZ=0.12.0 \
  row preflight-unpinned-cargo-fuzz 3 '^INSTRUMENT: cargo-fuzz 0\.12\.0 is not the pinned cargo-fuzz 0\.13\.2' '' -- preflight
for pkg in "$B" "$M"; do
  manifest "MIT OR Apache-2.0 OR NCSA" "$pkg"
  row "preflight-license-misquoted-[${pkg#"$T"/crates/}]" 3 "^INSTRUMENT: .*does not quote libfuzzer-sys's declared license '\(MIT OR Apache-2\.0\) AND NCSA'" '' -- preflight
  manifest "(MIT OR Apache-2.0) AND NCSA" "$pkg"
done
mv "$M/Cargo.lock" "$T/mesh-cert.lock"
row preflight-checks-the-mesh-cert-lock 3 "^INSTRUMENT: .*proxenos-mesh-cert/fuzz/Cargo.lock is missing" '' -- preflight
mv "$T/mesh-cert.lock" "$M/Cargo.lock"

# Each target runs in ITS package: a target sent to the other package's
# --fuzz-dir is an unexpected call to the fake cargo (exit 99).
for target in voucher_decode verify_voucher verify_basic_voucher; do
  mkdir -p "$M/corpus/$target"
  printf 'seed1' >"$M/corpus/$target/one"
  FAKE_EXPECT_DIR="$M" FAKE_TRANSCRIPT='INFO: seed corpus: files: 1 min: 5b max: 5b total: 5b rss: 40Mb' \
    WANT_COUNTS='{"run": 1, "failed": 0}' \
    row "replay-runs-$target-in-mesh-cert" 0 "^replay: $target — 1 seed\(s\) replayed clean" 'INSTRUMENT' -- replay "$target"
  FAKE_EXPECT_DIR="$M" WANT_COUNTS='{"run": 1, "failed": 0}' \
    row "explore-runs-$target-in-mesh-cert" 0 "^explore: $target — 60s, no finding" 'usage:|INSTRUMENT' -- explore "$target" 60
done

# A target's seed archive: extracted beside the named seeds, counted with them,
# passed as the second corpus dir, and gone afterwards on every exit path.
ARCHIVE="$M/corpus/verify_voucher_seed_corpus.zip"
export FAKE_EXTRACTION_RECORD="$T/extraction"
# Through the producer, so the archive fuzz.sh reads here is the shape it ships.
make_archive() { # the entries' names, each holding its own name
  local merged="$T/merged" named="$T/named" name
  rm -rf "$merged" "$named"
  mkdir -p "$merged" "$named"
  for name in "$@"; do printf '%s' "$name" >"$merged/$name"; done
  python3 scripts/fuzz-seed-archive.py "$merged" "$named" "$ARCHIVE" >/dev/null
}
# The one thing the producer refuses to build: a valid zip with no entries.
empty_archive() {
  python3 -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1], "w").close()' "$ARCHIVE"
}
extraction_is_gone() {
  local verdict=PASS
  if [ ! -s "$FAKE_EXTRACTION_RECORD" ] || [ -e "$(cat "$FAKE_EXTRACTION_RECORD")" ]; then
    verdict="FAIL (extraction not recorded, or still there)"
    fails=$((fails + 1))
  fi
  echo "$verdict  $1-removes-the-extraction"
  : >"$FAKE_EXTRACTION_RECORD"
}
make_archive table-entry-1 table-entry-2
FAKE_EXPECT_DIR="$M" FAKE_EXPECT_ENTRY=table-entry-1 FAKE_TRANSCRIPT='INFO: seed corpus: files: 3 min: 2b max: 5b total: 9b rss: 40Mb' \
  WANT_COUNTS='{"run": 3, "failed": 0}' row replay-counts-the-archive-with-the-named-seeds 0 '^replay: verify_voucher — 3 seed\(s\) replayed clean' 'INSTRUMENT' -- replay verify_voucher
extraction_is_gone replay
FAKE_EXPECT_DIR="$M" FAKE_EXPECT_ENTRY=table-entry-1 FAKE_TRANSCRIPT='INFO: seed corpus: files: 1 min: 5b max: 5b total: 5b rss: 40Mb' \
  row replay-refuses-a-run-that-skipped-the-archive 3 "^INSTRUMENT: libFuzzer did not report 'seed corpus: files: 3'" '' -- replay verify_voucher
extraction_is_gone replay-instrument
FAKE_EXPECT_DIR="$M" FAKE_EXPECT_ENTRY=table-entry-1 FAKE_EXIT=77 FAKE_TRANSCRIPT="$CRASH_TRANSCRIPT" \
  WANT_COUNTS='{"run": 3, "failed": 1}' \
  row replay-crash-with-an-archive-keeps-its-status 77 '^replay: verify_voucher — exited 77' 'INSTRUMENT' -- replay verify_voucher
extraction_is_gone replay-crash
FAKE_EXPECT_DIR="$M" FAKE_EXPECT_ENTRY=table-entry-2 WANT_COUNTS='{"run": 1, "failed": 0}' \
  row explore-passes-the-archive-second 0 '' 'usage:|INSTRUMENT' -- explore verify_voucher 60
extraction_is_gone explore
# No temp dir, whether mktemp fails or prints nothing: refused, and nothing
# extracted where fuzz.sh runs, its own repo root; the run must not read as a
# clean replay of the named seeds alone. These rows run a COPY of fuzz.sh under
# the scratch tree, so a regression lands its files there, never in the real repo.
mkdir -p "$T/scripts"
cp scripts/fuzz.sh "$T/scripts/fuzz.sh"
no_extraction_in_the_repo_root() {
  local verdict=PASS entry
  for entry in table-entry-1 table-entry-2; do
    if [ -e "$T/$entry" ]; then
      verdict="FAIL (extracted $entry into the repo root)"
      rm -f "$T/$entry"
    fi
  done
  [ "$verdict" = PASS ] || fails=$((fails + 1))
  echo "$verdict  $1-extracts-nothing-into-the-repo-root"
}
for mode in "replay verify_voucher" "explore verify_voucher 60"; do
  # shellcheck disable=SC2086
  FUZZ_SH="$T/scripts/fuzz.sh" FAKE_EXPECT_DIR="$M" FAKE_MKTEMP_D_FAILS=1 \
    row "${mode%% *}-refuses-when-mktemp-fails" 3 '^INSTRUMENT: could not make a temp dir' 'replayed clean' -- $mode
  no_extraction_in_the_repo_root "${mode%% *}-mktemp-fails"
  # shellcheck disable=SC2086
  FUZZ_SH="$T/scripts/fuzz.sh" FAKE_EXPECT_DIR="$M" FAKE_MKTEMP_D_PRINTS_NOTHING=1 \
    row "${mode%% *}-refuses-when-mktemp-prints-nothing" 3 '^INSTRUMENT: could not make a temp dir' 'replayed clean' -- $mode
  no_extraction_in_the_repo_root "${mode%% *}-mktemp-prints-nothing"
done
empty_archive
FAKE_EXPECT_DIR="$M" \
  row replay-refuses-an-empty-archive 3 '^INSTRUMENT: empty seed archive for verify_voucher' '' -- replay verify_voucher
extraction_is_gone replay-empty-archive
printf 'not a zip' >"$ARCHIVE"
FAKE_EXPECT_DIR="$M" \
  row replay-refuses-a-corrupt-archive 3 '^INSTRUMENT: could not extract .*verify_voucher_seed_corpus\.zip' '' -- replay verify_voucher
extraction_is_gone replay-corrupt-archive
FAKE_EXPECT_DIR="$M" \
  row explore-refuses-a-corrupt-archive 3 '^INSTRUMENT: could not extract ' '' -- explore verify_voucher 60
extraction_is_gone explore-corrupt-archive
rm -f "$ARCHIVE"

# scripts/fuzz-seed-archive.py: the reproducibility the zips' sha256s rest on.
check() { # <name> <command...>
  local name="$1"
  shift
  if "$@" >/dev/null 2>&1; then
    echo "PASS  $name"
  else
    echo "FAIL  $name"
    fails=$((fails + 1))
  fi
}
A="$T/archive"
mkdir -p "$A/named" "$A/merged" "$A/only-named"
printf 'seed' >"$A/named/pinned"
printf 'seed' >"$A/merged/hash-of-the-seed"
printf 'seed' >"$A/only-named/hash-of-the-seed"
printf 'two' >"$A/merged/b"
printf 'one' >"$A/merged/a"
touch -t 202001010000 "$A/merged/a"
produce() { python3 scripts/fuzz-seed-archive.py "$A/merged" "$A/named" "$1"; }
produce "$A/first.zip" >/dev/null
touch "$A/merged/a"
produce "$A/second.zip" >/dev/null
check producer-same-bytes-twice cmp "$A/first.zip" "$A/second.zip"
check producer-entry-shape python3 -c '
import stat, sys, zipfile
infos = zipfile.ZipFile(sys.argv[1]).infolist()
assert [i.filename for i in infos] == ["a", "b"], "sorted, the named seed left out by content"
for i in infos:
    assert i.compress_type == zipfile.ZIP_STORED
    assert i.date_time == (1980, 1, 1, 0, 0, 0)
    assert stat.S_IMODE(i.external_attr >> 16) == 0o644
    assert i.extra == b""
' "$A/first.zip"
cp "$A/first.zip" "$A/kept.zip"
if python3 scripts/fuzz-seed-archive.py "$A/only-named" "$A/named" "$A/kept.zip" >/dev/null 2>&1; then
  echo "FAIL  producer-refuses-nothing-beyond-the-named-seeds"; fails=$((fails + 1))
else
  echo "PASS  producer-refuses-nothing-beyond-the-named-seeds"
fi
check producer-refusal-keeps-the-existing-archive cmp "$A/first.zip" "$A/kept.zip"
# Each committed zip is exactly what the producer builds from its own entries.
for target in voucher_decode verify_voucher verify_basic_voucher; do
  zip="crates/proxenos-mesh-cert/fuzz/corpus/${target}_seed_corpus.zip"
  mkdir -p "$A/$target"
  python3 -m zipfile -e "$zip" "$A/$target" >/dev/null
  python3 scripts/fuzz-seed-archive.py "$A/$target" "crates/proxenos-mesh-cert/fuzz/corpus/$target" "$A/$target.zip" >/dev/null
  check "committed-$target-archive-is-the-producers-output" cmp "$zip" "$A/$target.zip"
done

# replay: libFuzzer's count rules (C25), then the status before the count (C24)
FAKE_TRANSCRIPT="$SEED_LINE" WANT_COUNTS='{"run": 3, "failed": 0}' \
  row replay-counts-like-libfuzzer 0 '^replay: framing — 3 seed\(s\) replayed clean' 'INSTRUMENT' -- replay framing
FAKE_TRANSCRIPT="$CRASH_TRANSCRIPT" FAKE_EXIT=1 WANT_COUNTS='{"run": 3, "failed": 1}' \
  row replay-crash-on-probe-is-the-crash 1 'crash-da39a3ee' 'INSTRUMENT' -- replay framing
# A nonzero exit with no libFuzzer artifact measured nothing: INSTRUMENT, the
# build error still in the output above it.
FAKE_TRANSCRIPT="$BUILD_ERROR" FAKE_EXIT=101 \
  row replay-build-error-is-instrument 3 '^INSTRUMENT: cargo fuzz run exited 101 for framing with no libFuzzer artifact' '' -- replay framing
FAKE_TRANSCRIPT="$BUILD_ERROR" FAKE_EXIT=101 \
  row replay-build-error-keeps-the-build-output 3 'E0425' '' -- replay framing
FAKE_TRANSCRIPT="$CRASH_TRANSCRIPT" FAKE_EXIT=1 WANT_COUNTS='{"run": 1, "failed": 1}' \
  row explore-crash-is-the-crash 1 '^explore: tbs — exited 1' 'INSTRUMENT' -- explore tbs 60
FAKE_TRANSCRIPT="$BUILD_ERROR" FAKE_EXIT=101 \
  row explore-build-error-is-instrument 3 '^INSTRUMENT: cargo fuzz run exited 101 for tbs with no libFuzzer artifact' '' -- explore tbs 60
# A temp file mktemp could not make is an instrument fault before the run,
# never a crash misread as one with no artifact (fuzz.sh runs without -e): the
# preflight's metadata file, then each run's log (the 2nd file mktemp). Through
# the fake, not TMPDIR: BSD mktemp falls back to /tmp when TMPDIR is missing.
FAKE_MKTEMP_FILE_FAILS_AT=1 FAKE_MKTEMP_FILE_CALLS="$T/mktemp-calls-preflight" \
  row preflight-no-metadata-file-is-instrument 3 '^INSTRUMENT: could not make a temp file' '' -- preflight
FAKE_MKTEMP_FILE_FAILS_AT=2 FAKE_MKTEMP_FILE_CALLS="$T/mktemp-calls-replay" \
FAKE_TRANSCRIPT="$CRASH_TRANSCRIPT" FAKE_EXIT=1 \
  row replay-no-log-file-is-instrument-before-the-run 3 '^INSTRUMENT: could not make a temp file' 'crash-da39a3ee' -- replay framing
FAKE_MKTEMP_FILE_FAILS_AT=2 FAKE_MKTEMP_FILE_CALLS="$T/mktemp-calls-explore" \
FAKE_TRANSCRIPT="$CRASH_TRANSCRIPT" FAKE_EXIT=1 \
  row explore-no-log-file-is-instrument-before-the-run 3 '^INSTRUMENT: could not make a temp file' 'crash-da39a3ee' -- explore tbs 60
# A slow input's slow-unit- file is no finding: a run killed after it
# (137, the OOM killer) measured nothing.
FAKE_TRANSCRIPT="$SLOW_TRANSCRIPT" FAKE_EXIT=137 \
  row explore-slow-unit-then-killed-is-instrument 3 '^INSTRUMENT: cargo fuzz run exited 137 for tbs with no libFuzzer artifact' '' -- explore tbs 60
FAKE_TRANSCRIPT='INFO: A corpus is not provided, starting from an empty corpus' \
  row replay-no-corpus-is-instrument 3 '^INSTRUMENT: libFuzzer ran framing without the corpus' '' -- replay framing
FAKE_TRANSCRIPT='INFO: seed corpus: files: 2 min: 5b max: 5b total: 10b rss: 40Mb' \
  row replay-seed-count-mismatch-is-instrument 3 "^INSTRUMENT: libFuzzer did not report 'seed corpus: files: 3'" '' -- replay framing
rm -rf "$B/corpus/framing"; mkdir -p "$B/corpus/framing"; : >"$B/corpus/framing/empty"
row replay-only-a-zero-byte-seed-is-empty 3 '^INSTRUMENT: empty corpus' '' -- replay framing
corpus

# Directory symlinks are terminal entries in libFuzzer's POSIX traversal:
# stat follows them for size, but their children are never enumerated. A
# parent cycle is therefore one entry, not an instruction to recurse.
mkdir -p "$T/external"
printf 'seed1' >"$T/external/one"
printf 'seed2' >"$T/external/two"
for shape in directory-link parent-cycle newline-name dot-file leading-dash dangling-link self-link; do
  rm -rf "$B/corpus/framing"
  mkdir -p "$B/corpus/framing"
  expected=1
  case "$shape" in
    directory-link) ln -s "$T/external" "$B/corpus/framing/link" ;;
    parent-cycle) ln -s . "$B/corpus/framing/loop" ;;
    newline-name) printf 'seed1' >"$B/corpus/framing/"$'one\ntwo' ;;
    dot-file) printf 'seed1' >"$B/corpus/framing/.seed" ;;
    leading-dash) printf 'seed1' >"$B/corpus/framing/-seed" ;;
    dangling-link) ln -s absent "$B/corpus/framing/link"; expected=0 ;;
    self-link) ln -s link "$B/corpus/framing/link"; expected=0 ;;
  esac
  if [ "$expected" -eq 1 ]; then
    FAKE_TRANSCRIPT='INFO: seed corpus: files: 1 min: 5b max: 5b total: 5b rss: 40Mb' WANT_COUNTS='{"run": 1, "failed": 0}' \
      row "replay-counts-$shape" 0 '^replay: framing — 1 seed\(s\) replayed clean' 'INSTRUMENT' -- replay framing
  else
    row "replay-does-not-count-$shape" 3 '^INSTRUMENT: empty corpus' '' -- replay framing
  fi
done
rm -rf "$B/corpus/framing"
row replay-corpus-traversal-failure-is-instrument 3 '^INSTRUMENT: could not enumerate corpus' '' -- replay framing
corpus

# explore: the time bounds (C28) and usage
for t in 0 000 1501 1800 99999999999999999999 60x -5 ''; do
  row "explore-refuses-time-[$t]" 2 '^usage:' '' -- explore tbs "$t"
done
for t in 1 600 1500; do
  WANT_COUNTS='{"run": 1, "failed": 0}' row "explore-admits-time-[$t]" 0 '' 'usage:' -- explore tbs "$t"
done
row explore-missing-time 2 '^usage:' '' -- explore tbs
row unknown-target 2 '^usage:' '' -- replay nope
row unknown-command 2 '^usage:' '' -- frobnicate

if [ "$fails" -ne 0 ]; then
  echo "fuzz-sh-table: $fails row(s) FAILED"
  exit 1
fi
echo "fuzz-sh-table: every row PASSED"
