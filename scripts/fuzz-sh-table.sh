#!/usr/bin/env bash
# The table over scripts/fuzz.sh's OWN logic (gortyn/3.1 review, C24/C25/
# C26/C28/C37): the exit-status-before-seed-count ordering, libFuzzer's
# seed-count rules, the cargo-fuzz pin, the libfuzzer-sys license quote and
# the explore time bounds — each a row that discriminates the pre-fix script
# (the C24 crash-on-probe row read INSTRUMENT; the C25 corpus row counted
# five where libFuzzer counts three; the bound rows admitted 0 and 1800).
#
# No toolchain is touched: a fake `cargo` and `rustup` on PATH answer the
# script's calls from FAKE_* variables, and FUZZ_ROOT points the script at a
# scratch tree holding both stub packages (manifest, lock, corpus); the fake
# cargo checks each call names the package its target belongs to. One line per row,
# PASS/FAIL; exit 1 if any row failed. Registered as panoptest's
# `fuzz-sh-table` suite (the first member of the `fuzz-replay` gate) and run
# by ci.yml's `fuzz` job before the replays.
set -uo pipefail
cd "$(dirname "$0")/.."

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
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
      printf '%s\n' "$7" >"$FAKE_EXTRACTION_RECORD"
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
chmod +x "$T/bin/rustup" "$T/bin/cargo"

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
BUILD_ERROR=$'error[E0425]: cannot find value `nope` in this scope\nError: failed to build fuzz script'

fails=0
nightly="$(sed -n 's/^NIGHTLY=//p' scripts/fuzz.sh)"
# row <name> <expected exit> <stdout must match (regex, or "")> <stdout must NOT match (regex, or "")> -- <fuzz.sh args>
row() {
  local name="$1" want="$2" must="$3" mustnot="$4"
  shift 5
  local out got
  out="$(PATH="$T/bin:$PATH" FUZZ_ROOT="$T" FAKE_BROKER="$B" FAKE_MESH_CERT="$M" \
    FAKE_EXPECT_DIR="${FAKE_EXPECT_DIR:-$B}" \
    FAKE_EXPECT_NIGHTLY="$nightly" FAKE_EXPECT_MODE="${1:-}" \
    FAKE_EXPECT_TARGET="${2:-}" FAKE_EXPECT_SECONDS="${3:-}" \
    scripts/fuzz.sh "$@" 2>&1)"
  got=$?
  local verdict=PASS
  [ "$got" = "$want" ] || verdict="FAIL (exit $got, want $want)"
  if [ -n "$must" ] && ! grep -qE -- "$must" <<<"$out"; then verdict="FAIL (stdout lacks /$must/)"; fi
  if [ -n "$mustnot" ] && grep -qE -- "$mustnot" <<<"$out"; then verdict="FAIL (stdout has /$mustnot/)"; fi
  echo "$verdict  $name"
  if [ "$verdict" != PASS ]; then fails=$((fails + 1)); printf '%s\n' "$out" | sed 's/^/    | /'; fi
}

# preflight: the pins and the license quote
row preflight-clean 0 '^preflight: nightly-[0-9-]+, cargo-fuzz 0\.13\.2, ' 'INSTRUMENT' -- preflight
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
    row "replay-runs-$target-in-mesh-cert" 0 "^replay: $target — 1 seed\(s\) replayed clean" 'INSTRUMENT' -- replay "$target"
  FAKE_EXPECT_DIR="$M" \
    row "explore-runs-$target-in-mesh-cert" 0 '' 'usage:|INSTRUMENT' -- explore "$target" 60
done

# A target's seed archive: extracted beside the named seeds, counted with them,
# passed as the second corpus dir, and gone afterwards on every exit path.
ARCHIVE="$M/corpus/verify_voucher_seed_corpus.zip"
export FAKE_EXTRACTION_RECORD="$T/extraction"
make_archive() { # the entries' names, each holding its own name
  python3 -c 'import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as z:
    for name in sys.argv[2:]:
        z.writestr(name, name)' "$ARCHIVE" "$@"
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
make_archive h1 h2
FAKE_EXPECT_DIR="$M" FAKE_EXPECT_ENTRY=h1 FAKE_TRANSCRIPT='INFO: seed corpus: files: 3 min: 2b max: 5b total: 9b rss: 40Mb' \
  row replay-counts-the-archive-with-the-named-seeds 0 '^replay: verify_voucher — 3 seed\(s\) replayed clean' 'INSTRUMENT' -- replay verify_voucher
extraction_is_gone replay
FAKE_EXPECT_DIR="$M" FAKE_EXPECT_ENTRY=h1 FAKE_TRANSCRIPT='INFO: seed corpus: files: 1 min: 5b max: 5b total: 5b rss: 40Mb' \
  row replay-refuses-a-run-that-skipped-the-archive 3 "^INSTRUMENT: libFuzzer did not report 'seed corpus: files: 3'" '' -- replay verify_voucher
extraction_is_gone replay-instrument
FAKE_EXPECT_DIR="$M" FAKE_EXPECT_ENTRY=h1 FAKE_EXIT=77 \
  row replay-crash-with-an-archive-keeps-its-status 77 '^replay: verify_voucher — exited 77' 'INSTRUMENT' -- replay verify_voucher
extraction_is_gone replay-crash
FAKE_EXPECT_DIR="$M" FAKE_EXPECT_ENTRY=h2 \
  row explore-passes-the-archive-second 0 '' 'usage:|INSTRUMENT' -- explore verify_voucher 60
extraction_is_gone explore
make_archive
FAKE_EXPECT_DIR="$M" \
  row replay-refuses-an-empty-archive 3 '^INSTRUMENT: empty seed archive for verify_voucher' '' -- replay verify_voucher
printf 'not a zip' >"$ARCHIVE"
FAKE_EXPECT_DIR="$M" \
  row replay-refuses-a-corrupt-archive 3 '^INSTRUMENT: could not extract .*verify_voucher_seed_corpus\.zip' '' -- replay verify_voucher
FAKE_EXPECT_DIR="$M" \
  row explore-refuses-a-corrupt-archive 3 '^INSTRUMENT: could not extract ' '' -- explore verify_voucher 60
rm -f "$ARCHIVE"

# replay: libFuzzer's count rules (C25), then the status before the count (C24)
FAKE_TRANSCRIPT="$SEED_LINE" \
  row replay-counts-like-libfuzzer 0 '^replay: framing — 3 seed\(s\) replayed clean' 'INSTRUMENT' -- replay framing
FAKE_TRANSCRIPT="$CRASH_TRANSCRIPT" FAKE_EXIT=1 \
  row replay-crash-on-probe-is-the-crash 1 'crash-da39a3ee' 'INSTRUMENT' -- replay framing
FAKE_TRANSCRIPT="$BUILD_ERROR" FAKE_EXIT=101 \
  row replay-build-error-is-the-build-error 101 'E0425' 'INSTRUMENT' -- replay framing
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
    FAKE_TRANSCRIPT='INFO: seed corpus: files: 1 min: 5b max: 5b total: 5b rss: 40Mb' \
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
  row "explore-admits-time-[$t]" 0 '' 'usage:' -- explore tbs "$t"
done
row explore-missing-time 2 '^usage:' '' -- explore tbs
row unknown-target 2 '^usage:' '' -- replay nope
row unknown-command 2 '^usage:' '' -- frobnicate

if [ "$fails" -ne 0 ]; then
  echo "fuzz-sh-table: $fails row(s) FAILED"
  exit 1
fi
echo "fuzz-sh-table: every row PASSED"
