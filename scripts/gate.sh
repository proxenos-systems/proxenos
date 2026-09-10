#!/usr/bin/env bash
# Proxenos acceptance gate — a token-efficient wrapper around the checks every
# commit must leave green (CLAUDE.md). One PASS/FAIL line per gate; full output
# is shown ONLY for a failing gate, so a green run is a handful of lines.
#
# Tiers:
#   scripts/gate.sh          full (default): fmt, clippy, nextest, doctests, doc
#   scripts/gate.sh fast     inner-loop:     fmt, clippy, nextest   (skips doctests + doc)
#   scripts/gate.sh win      the Windows lane's clippy, cross-checked locally for
#                            x86_64-pc-windows-gnu (~30 s warm; see below)
#   scripts/gate.sh avf      the opt-in macOS AVF VM suite (see below)
#
# `fast` is for quick iteration during a change; the FULL gate is what a commit
# must pass. The test gate uses cargo-nextest when present (honoring the
# serial-sandboxes group in .config/nextest.toml). The full tier ALSO runs
# `cargo test --doc` — nextest does not run doctests, and the workspace's
# executable doctests are normative compile_fail structural guards. Both tiers
# fall back to `cargo test --workspace` (doctests included) when nextest is not
# installed.
set -uo pipefail
cd "$(dirname "$0")/.."

tier="${1:-full}"
case "$tier" in
  full|fast|avf|win) ;;
  *) echo "usage: gate.sh [full|fast|avf|win]  (got: $tier)" >&2; exit 2 ;;
esac

failed=0
run() {
  local name="$1"; shift
  local log; log="$(mktemp)"
  if "$@" >"$log" 2>&1; then
    printf 'PASS  %s\n' "$name"
  else
    printf 'FAIL  %s\n' "$name"
    echo "----- $name output -----"; cat "$log"; echo "----- end $name -----"
    failed=1
  fi
  rm -f "$log"
}

# The `win` tier is the local instrument for a whole class of defect the other
# tiers cannot see: an item behind `#[cfg(unix)]` (a module, a fn, an import)
# referenced from a file every backend compiles — `control_host.rs`, `codec.rs`,
# a `mod.rs` — builds on macOS AND Linux (both `unix`) and fails ONLY on the
# Windows lane, which runs on the pull_request trigger alone. gortyn/3.3 paid two
# fix + re-collection rounds (~15 min each) for one such gate and the
# `unused_imports` it uncovered (a module-level dead-code allow does not cover
# that lint). This tier runs the lane's own command against the gnu Windows
# target instead of the msvc one: `cfg(windows)`, `cfg(unix)` and every lint
# resolve identically, and the gnu target cross-compiles here (mingw-w64 builds
# the C `-sys` crates; the msvc target dies in zstd-sys without the Windows CRT
# headers). The FULL workspace is in, the prover included — the lane's
# self-hosted job (baldur) runs it that way; `cargo clippy` links nothing, so
# z3-sys only emits its link flags. Not a substitute for the lane (msvc-only
# surfaces and the tests themselves still need baldur), but it turns a
# five-minute CI round trip into thirty seconds before the push. Prerequisites:
#   rustup target add x86_64-pc-windows-gnu
#   brew install mingw-w64   |   apt install mingw-w64   |   dnf install mingw64-gcc
# Missing either is exit 2 (an instrument gap), never a silent pass — the
# pre-push hook reports that as a loud SKIP and lets the push through.
if [ "$tier" = win ]; then
  win_target=x86_64-pc-windows-gnu
  if ! rustup target list --installed 2>/dev/null | grep -qx "$win_target"; then
    echo "gate.sh win needs the $win_target target:  rustup target add $win_target" >&2
    exit 2
  fi
  if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
    echo "gate.sh win needs mingw-w64 (the C -sys crates compile for the target):  brew install mingw-w64  |  apt install mingw-w64  |  dnf install mingw64-gcc" >&2
    exit 2
  fi
  run "win (clippy $win_target)" cargo clippy --target "$win_target" --workspace --all-targets -- -D warnings
  if [ "$failed" -ne 0 ]; then echo "GATE: FAILED (win)"; exit 1; fi
  echo "GATE: PASSED (win)"; exit 0
fi

# The `avf` tier is the opt-in macOS AVF VM suite (PROXENOS_LIVE_AVF_TESTS) that the
# default gate skips — the pre-push hook runs this when sandbox/AVF paths change, and
# it is the targeted "did I break AVF?" check. (For a FULL final validation run
# `PROXENOS_LIVE_AVF_TESTS=1 scripts/gate.sh` — the whole gate with AVF on.) AVF needs
# Apple Silicon + a non-empty embedded guest image; on other hosts the tests self-skip.
# The avf-vms nextest group bounds the host-wide concurrent-VM count.
if [ "$tier" = avf ]; then
  command -v cargo-nextest >/dev/null 2>&1 || { echo "gate.sh avf needs cargo-nextest" >&2; exit 2; }
  export PROXENOS_LIVE_AVF_TESTS=1
  scripts/warm-macos-test-binaries.sh default || true
  # The proxenos-sandbox live-VM tests boot AVF inside the TEST process (there
  # is no proxd to sign), so the test binary itself needs the virtualization
  # entitlement — unsigned, every one of them PARITY-SKIPs and the lane reads
  # green over nothing (gortyn/3.3: the supervisor-cancellation pin was found
  # skipping this way). Sign it after the build, before the run.
  avf_filter='(package(proxenos-sandbox) & test(native_macos_vm)) | (package(proxenos-daemon) & test(_live_e2e_macos)) | (package(proxenos-daemon) & test(/^ssh_e2e::g1_macos::/))'
  run "avf (build)" cargo nextest run --workspace --no-run -E "$avf_filter"
  # Listed with --workspace, like the run: a `-p proxenos-sandbox` listing
  # resolves features for that package alone and names a DIFFERENT
  # integration-<hash> binary than the workspace-unified build the run execs.
  sandbox_it="$(cargo nextest list --workspace --list-type binaries-only --message-format json 2>/dev/null \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["rust-binaries"]["proxenos-sandbox::integration"]["binary-path"])')"
  run "avf (sign the sandbox test binary)" scripts/codesign-proxd-macos.sh "$sandbox_it"
  # Passing tests keep their output so a PARITY-SKIP is visible on a green lane.
  avf_log="$(mktemp)"
  if cargo nextest run --workspace --success-output immediate -E "$avf_filter" >"$avf_log" 2>&1; then
    printf 'PASS  %s\n' "avf (nextest)"
  else
    printf 'FAIL  %s\n' "avf (nextest)"
    echo "----- avf (nextest) output -----"; cat "$avf_log"; echo "----- end avf (nextest) -----"
    failed=1
  fi
  if grep -q 'PARITY-SKIP' "$avf_log"; then
    echo "WARN  avf: the sandbox live-VM arm did not run — $(grep -c 'PARITY-SKIP' "$avf_log") PARITY-SKIP line(s):"
    grep 'PARITY-SKIP' "$avf_log" | sed 's/^/      /' | sort -u
  fi
  rm -f "$avf_log"
  if [ "$failed" -ne 0 ]; then echo "GATE: FAILED (avf)"; exit 1; fi
  echo "GATE: PASSED (avf)"; exit 0
fi

run "fmt"    cargo fmt --all -- --check
run "clippy" cargo clippy --workspace --all-targets -- -D warnings
if command -v cargo-nextest >/dev/null 2>&1; then
  # macOS only: pre-warm the freshly-built test binaries at bounded concurrency
  # so the kernel's first-exec security assessment doesn't thrash syspolicyd
  # under nextest's concurrent `--list` enumeration (a multi-minute wedge
  # otherwise). No-op on every other host. See the script header for the why.
  scripts/warm-macos-test-binaries.sh default || true
  run "test (nextest)" cargo nextest run --workspace
  if [ "$tier" = full ]; then
    run "doctests"     cargo test --doc --workspace
  fi
else
  echo "NOTE  cargo-nextest not found; using cargo test --workspace (doctests included)"
  run "test"           cargo test --workspace
fi
if [ "$tier" = full ]; then
  run "doc" env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
fi

# Advisory only (never affects exit status): CLAUDE.md is loaded into every
# agent session, so its size is a per-session context cost. The ~40k target and
# the condensation rules live in its own preamble.
claude_md_bytes=$(wc -c < CLAUDE.md | tr -d ' ')
if [ "$claude_md_bytes" -gt 40000 ]; then
  echo "WARN  CLAUDE.md is ${claude_md_bytes} bytes (target <= 40000) — see its preamble maintenance rules"
fi

if [ "$failed" -ne 0 ]; then echo "GATE: FAILED ($tier)"; exit 1; fi
echo "GATE: PASSED ($tier)"
