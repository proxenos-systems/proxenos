#!/usr/bin/env bash
# The cargo-fuzz lane for the ssh-agent protocol core (gortyn/3.1, P3-8):
# crates/proxenos-ssh-agent-broker/fuzz — three libFuzzer targets (framing,
# tbs, session_bind) — and for the relay formats (release-readiness T8.4):
# crates/proxenos-mesh-cert/fuzz — three more (voucher_decode,
# verify_voucher, verify_basic_voucher). Target names are unique across the
# two packages, and each name maps to its package (fuzz_dir_of). A committed
# seed corpus per target, an author-side instrument like the panoptest
# mutation sweeps (never in gate.sh). CI: ci.yml's `fuzz` job
# replays every target's seeds behind the lane's own path filter;
# fuzz-explore.yml runs all six explores weekly and on dispatch — both
# through this script.
#
#   scripts/fuzz.sh preflight              the toolchain, cargo-fuzz, both locks
#   scripts/fuzz.sh replay <target>        every committed seed once (-runs=0)
#   scripts/fuzz.sh explore <target> <s>   libFuzzer for <s> seconds, 1..1500
#
# This file is the ONE home of the two pins: the nightly date (NIGHTLY=) and
# the cargo-fuzz version (CARGO_FUZZ=). cargo-fuzz needs -Zsanitizer, and a
# floating `nightly` would make two boxes fuzz on two compilers; cargo-fuzz's
# defaults (the sanitizer, the sancov flags, debug assertions) shape the
# build the same way, so preflight refuses any other version rather than
# noting it. Both YAMLs read the pins from here (`sed -n 's/^NIGHTLY=//p'`).
# Bump a pin here; a nightly bump regenerates BOTH fuzz packages' Cargo.lock
# in the same commit (preflight checks both).
#
# Exit codes: 0 the run passed · 2 usage · 3 INSTRUMENT (the instrument could
# not measure — the nightly or the pinned cargo-fuzz missing, the lock
# missing or stale, an empty corpus, a seed archive that is corrupt, empty or
# has nowhere to extract to, libFuzzer not reporting the seed count, or a
# run that exited nonzero with no libFuzzer artifact: a build error, a
# killed cargo) · anything else is libFuzzer's own finding (a crash,
# timeout, OOM or leak), passed through with its `Test unit written to`
# artifact path in the output (a crash-, timeout-, oom- or leak- file; a
# slow-unit- file is libFuzzer's report of a slow input, not a finding). The exit status is judged BEFORE the
# seed-count line is looked for: libFuzzer prints that line only after its
# empty-input probe, so a crash on the probe never reads as a seed-count
# fault. 3 rather than 4 deliberately: 4 is panoptest's own instrument_error
# code, and a child exiting 4 would read like it to a human.
#
# The fuzz suites use panoptest's `declared` parser. When panoptest sets
# PANOPTEST_COUNTS_FILE, a run that measured writes {"run": N, "failed": M}
# there: preflight {2, 0} (both packages); replay {seeds, 0} clean or
# {seeds, 1} on a finding; explore {1, 0} or {1, 1}. Usage and INSTRUMENT
# exits write none, which panoptest reads as instrument_error.
#
# The seed count is computed with libFuzzer's own rules (FuzzerIO.cpp
# GetSizedFilesFromDir + ListFilesInDirRecursive): files AND symlinks,
# recursively, zero-length files dropped, dot-DIRECTORIES skipped (dot-files
# kept). Symlinks are terminal entries, including links to directories;
# stat follows the link for its size, without traversing its children.
# Count entries rather than newline-delimited names.
#
# A target may also carry `corpus/<target>_seed_corpus.zip`, its harvested
# seeds (scripts/fuzz-seed-archive.py). Each run extracts it to a temp dir,
# passed as a SECOND corpus dir: libFuzzer reads both and writes new inputs only
# to the first, so an explore never touches the extraction, and the temp dir goes
# on every exit path. A target without an archive runs exactly as before.
#
# FUZZ_ROOT (the directory the package paths are relative to) is
# overridable from the environment for scripts/fuzz-sh-table.sh (the table
# over this script's own logic, driven by a fake cargo on PATH); nothing else
# sets it.
set -uo pipefail
cd "$(dirname "$0")/.."

NIGHTLY=nightly-2026-09-01
CARGO_FUZZ=0.13.2
FUZZ_ROOT="${FUZZ_ROOT:-}"
BROKER_FUZZ="${FUZZ_ROOT:+$FUZZ_ROOT/}crates/proxenos-ssh-agent-broker/fuzz"
MESH_CERT_FUZZ="${FUZZ_ROOT:+$FUZZ_ROOT/}crates/proxenos-mesh-cert/fuzz"
TARGETS="framing tbs session_bind voucher_decode verify_voucher verify_basic_voucher"
# The explore ceiling: panoptest's fuzz-explore suite caps at 30 min and the
# CI explore job at 60 min including a cold ASan build; 1500 s leaves the
# build and libFuzzer's seed replay their five minutes under the local cap.
# 0 is refused because -max_total_time=0 is libFuzzer's "no limit".
EXPLORE_MAX=1500

usage() {
  echo "usage: fuzz.sh preflight | replay <target> | explore <target> <seconds 1..$EXPLORE_MAX>   (targets: $TARGETS)" >&2
  exit 2
}

instrument() {
  # One line, one prefix: what could not be measured, and the fix.
  echo "INSTRUMENT: $1 — $2"
  exit 3
}

# Only when panoptest asked for them (the header).
counts() {
  [ -n "${PANOPTEST_COUNTS_FILE:-}" ] || return 0
  printf '{"run": %d, "failed": %d}\n' "$1" "$2" >"$PANOPTEST_COUNTS_FILE" \
    || instrument "could not write the counts to $PANOPTEST_COUNTS_FILE" "check the path panoptest set"
}

# A nonzero `cargo fuzz run`: a finding only when libFuzzer wrote a
# finding's artifact (a crash-, timeout-, oom- or leak- file, each printed
# as `Test unit written to`); without one the run broke around libFuzzer and
# measured nothing. A slow-unit- file prints the same phrase for an input
# that only ran slowly, so it is not a finding.
finding_or_instrument() { # <mode> <target> <status> <log> <runs>
  if grep -Eq 'Test unit written to (.*/)?(crash|timeout|oom|leak)-' "$4"; then
    rm -f "$4"
    counts "$5" 1
    echo "$1: $2 — exited $3 (the artifact path is in the output above)"
    exit "$3"
  fi
  rm -f "$4"
  instrument "cargo fuzz run exited $3 for $2 with no libFuzzer artifact" "a build error or a killed run: read the output above"
}

check_target() {
  case " $TARGETS " in
    *" $1 "*) ;;
    *) usage ;;
  esac
}

# The package a (checked) target lives in. Every target is named: a target
# added to TARGETS but not here is a usage error, never a silent default.
fuzz_dir_of() {
  case "$1" in
    framing|tbs|session_bind) echo "$BROKER_FUZZ" ;;
    voucher_decode|verify_voucher|verify_basic_voucher) echo "$MESH_CERT_FUZZ" ;;
    *) return 1 ;;
  esac
}

SEED_ARCHIVE_DIR=""
trap '[ -z "$SEED_ARCHIVE_DIR" ] || rm -rf "$SEED_ARCHIVE_DIR"' EXIT

# Extract $2's seed archive in package $1, if it has one, into SEED_ARCHIVE_DIR.
# A global, not printed: the EXIT trap has to see it from this shell.
extract_seed_archive() {
  local zip="$1/corpus/$2_seed_corpus.zip"
  [ -e "$zip" ] || return 0
  # The directory itself, not mktemp's status: an empty name would extract into
  # the repo root, and the run would then read as a clean replay of the named
  # seeds alone.
  SEED_ARCHIVE_DIR="$(mktemp -d)"
  [ -d "$SEED_ARCHIVE_DIR" ] \
    || instrument "could not make a temp dir for $zip" "check TMPDIR and its free space"
  python3 -m zipfile -e "$zip" "$SEED_ARCHIVE_DIR" >/dev/null 2>&1 \
    || instrument "could not extract $zip" "restore it (git checkout -- $zip); python3 on PATH"
}

# A file mktemp made, checked by the file itself, not mktemp's status: an
# empty name would send the run's output nowhere and a crash would then read
# as an instrument fault with no artifact (the script runs without -e).
tempfile_made() {
  [ -n "$1" ] && [ -f "$1" ] \
    || instrument "could not make a temp file" "check TMPDIR and its free space"
}

# libFuzzer's count of a corpus directory (see the header).
seed_count() {
  python3 - "$1" <<'PY'
import os
import sys

pending = [sys.argv[1]]
count = 0
try:
    while pending:
        with os.scandir(pending.pop()) as entries:
            for entry in entries:
                if entry.is_symlink() or entry.is_file(follow_symlinks=False):
                    # FileSize returns zero if stat fails (dangling/cyclic
                    # links included); a directory symlink has its own size.
                    try:
                        count += entry.stat().st_size > 0
                    except OSError:
                        pass
                elif entry.is_dir(follow_symlinks=False) and not entry.name.startswith("."):
                    pending.append(entry.path)
except OSError as error:
    print(error, file=sys.stderr)
    sys.exit(1)
print(count)
PY
}

# The toolchain and cargo-fuzz pins, then $1's lock and license quote.
preflight() {
  local FUZZ_DIR="$1"
  rustup run "$NIGHTLY" rustc -V >/dev/null 2>&1 \
    || instrument "$NIGHTLY is not installed" "rustup toolchain install $NIGHTLY --profile minimal"
  local have
  have="$(cargo fuzz --version 2>/dev/null)" \
    || instrument "cargo-fuzz is not installed" "cargo install cargo-fuzz --locked --version $CARGO_FUZZ"
  [ "$have" = "cargo-fuzz $CARGO_FUZZ" ] \
    || instrument "$have is not the pinned cargo-fuzz $CARGO_FUZZ" "cargo install cargo-fuzz --locked --version $CARGO_FUZZ (the pin's one home is CARGO_FUZZ= in scripts/fuzz.sh)"
  [ -f "$FUZZ_DIR/Cargo.lock" ] \
    || instrument "$FUZZ_DIR/Cargo.lock is missing" "cargo +$NIGHTLY generate-lockfile --manifest-path $FUZZ_DIR/Cargo.toml (commit it)"
  local meta
  meta="$(mktemp)"
  tempfile_made "$meta"
  cargo "+$NIGHTLY" metadata --manifest-path "$FUZZ_DIR/Cargo.toml" --locked --format-version 1 >"$meta" 2>/dev/null \
    || { rm -f "$meta"; instrument "$FUZZ_DIR/Cargo.lock is stale (cargo metadata --locked refused it)" "regenerate it under $NIGHTLY and commit it"; }
  # The manifest's license comment on libfuzzer-sys must quote the SPDX
  # expression the locked crate DECLARES (a licensing reader relies on the
  # comment; the fuzz package is outside deny.toml's scope).
  local declared
  declared="$(python3 -c 'import json,sys; print(next(p["license"] for p in json.load(sys.stdin)["packages"] if p["name"] == "libfuzzer-sys"))' <"$meta" 2>/dev/null)"
  rm -f "$meta"
  [ -n "$declared" ] \
    || instrument "could not read libfuzzer-sys's declared license from cargo metadata" "python3 on PATH, libfuzzer-sys in $FUZZ_DIR/Cargo.lock"
  grep -qF -- "$declared" "$FUZZ_DIR/Cargo.toml" \
    || instrument "$FUZZ_DIR/Cargo.toml does not quote libfuzzer-sys's declared license '$declared'" "fix the comment on the libfuzzer-sys dependency"
  echo "preflight: $NIGHTLY, $have, $FUZZ_DIR/Cargo.lock locked"
}

replay() {
  local target="$1"
  local FUZZ_DIR
  FUZZ_DIR="$(fuzz_dir_of "$target")" || usage
  preflight "$FUZZ_DIR"
  local dir="$FUZZ_DIR/corpus/$target"
  local n
  n=$(seed_count "$dir") \
    || instrument "could not enumerate corpus $dir" "check the directory and python3 on PATH"
  [ "$n" -gt 0 ] || instrument "empty corpus $dir" "the seed corpus is committed; restore it (git checkout -- $dir)"
  extract_seed_archive "$FUZZ_DIR" "$target"
  local corpora=()
  if [ -n "$SEED_ARCHIVE_DIR" ]; then
    corpora=("$dir" "$SEED_ARCHIVE_DIR")
    local harvested
    harvested=$(seed_count "$SEED_ARCHIVE_DIR") \
      || instrument "could not enumerate the extracted seed archive of $target" "check python3 on PATH"
    [ "$harvested" -gt 0 ] || instrument "empty seed archive for $target" "rebuild it (scripts/fuzz-seed-archive.py) or restore it"
    n=$((n + harvested))
  fi
  local log
  log="$(mktemp)"
  tempfile_made "$log"
  # -runs=0: each seed once, then exit. -timeout=30: libFuzzer's default
  # per-unit timeout is 1200 s, which would hit the suite cap first and read
  # as panoptest's instrument_error(timeout) with no artifact written.
  cargo "+$NIGHTLY" fuzz run --fuzz-dir "$FUZZ_DIR" "$target" ${corpora[@]+"${corpora[@]}"} -- -runs=0 -timeout=30 2>&1 | tee "$log"
  local status=${PIPESTATUS[0]}
  [ "$status" -eq 0 ] || finding_or_instrument replay "$target" "$status" "$log" "$n"
  if grep -q 'A corpus is not provided' "$log"; then
    rm -f "$log"
    instrument "libFuzzer ran $target without the corpus" "pass the corpus dir (cargo-fuzz defaults to $dir)"
  fi
  if ! grep -qE "^INFO: seed corpus: files: $n " "$log"; then
    rm -f "$log"
    instrument "libFuzzer did not report 'seed corpus: files: $n' for $target" "the seeds were not all read; check $dir${SEED_ARCHIVE_DIR:+, its seed archive} and the output above"
  fi
  rm -f "$log"
  counts "$n" 0
  echo "replay: $target — $n seed(s) replayed clean"
  exit 0
}

explore() {
  local target="$1" seconds="$2"
  local FUZZ_DIR
  FUZZ_DIR="$(fuzz_dir_of "$target")" || usage
  preflight "$FUZZ_DIR"
  extract_seed_archive "$FUZZ_DIR" "$target"
  local corpora=()
  [ -z "$SEED_ARCHIVE_DIR" ] || corpora=("$FUZZ_DIR/corpus/$target" "$SEED_ARCHIVE_DIR")
  local log
  log="$(mktemp)"
  tempfile_made "$log"
  # -timeout=60: a hang becomes a timeout artifact rather than the suite cap.
  cargo "+$NIGHTLY" fuzz run --fuzz-dir "$FUZZ_DIR" "$target" ${corpora[@]+"${corpora[@]}"} -- -max_total_time="$seconds" -timeout=60 2>&1 | tee "$log"
  local status=${PIPESTATUS[0]}
  [ "$status" -eq 0 ] || finding_or_instrument explore "$target" "$status" "$log" 1
  rm -f "$log"
  counts 1 0
  echo "explore: $target — ${seconds}s, no finding"
  exit 0
}

cmd="${1:-}"
case "$cmd" in
  preflight) [ $# -eq 1 ] || usage; preflight "$BROKER_FUZZ"; preflight "$MESH_CERT_FUZZ"; counts 2 0 ;;
  replay)    [ $# -eq 2 ] || usage; check_target "$2"; replay "$2" ;;
  explore)
    [ $# -eq 3 ] || usage
    check_target "$2"
    case "$3" in ''|*[!0-9]*) usage ;; esac
    { [ "$3" -ge 1 ] && [ "$3" -le "$EXPLORE_MAX" ]; } 2>/dev/null || usage
    explore "$2" "$3" ;;
  *) usage ;;
esac
