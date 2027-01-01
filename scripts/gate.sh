#!/usr/bin/env bash
# Proxenos acceptance gate — a token-efficient wrapper around the checks the
# acceptance gate runs (CLAUDE.md, "Acceptance gate"). One PASS/FAIL line per
# gate; full output is shown ONLY for a failing gate, so a green run is a
# handful of lines.
#
# Tiers:
#   scripts/gate.sh          full (default): lockfiles, fmt, clippy, spike check, nextest, doctests, doc
#   scripts/gate.sh fast     inner-loop:     lockfiles, fmt, clippy, spike check, nextest
#                            (skips doctests + doc)
#   scripts/gate.sh win      the Windows lane's clippy, cross-checked locally for
#                            x86_64-pc-windows-gnu, plus CI's rustdoc for the
#                            host and that target; for that target both cover
#                            the app's desktop half too (~30 s warm; see below)
#   scripts/gate.sh avf      the opt-in macOS AVF VM suite, under the mac-dev
#                            lock on macOS (as is full/fast with
#                            PROXENOS_LIVE_AVF_TESTS set; see below)
#   scripts/gate.sh app      the app's feature-gated desktop lane + the frontend
#                            checks (~6 s warm; ALSO run by the full tier)
#
# `fast` is for quick iteration during a change, and one of a review round's
# gates (the review-round skill's step 3); a round's gate counts for the commit
# holding the tree it gated. The FULL gate runs before a PR's first push and
# before claiming ready, a docs-only PR included (docs/build/review-process.md).
# The test gate runs cargo-nextest, the workspace runner (honoring
# the serial-sandboxes group in .config/nextest.toml); without it, full and
# fast refuse (exit 2) rather than fall back to plain `cargo test`, which is
# not a supported path for the workspace (.config/nextest.toml). The full tier
# ALSO runs `cargo test --doc` — nextest does not run doctests, and the
# workspace's executable doctests are normative compile_fail structural guards.
set -uo pipefail
cd "$(dirname "$0")/.."

tier="${1:-full}"
case "$tier" in
  full|fast|avf|win|app) ;;
  *) echo "usage: gate.sh [full|fast|avf|win|app]  (got: $tier)" >&2; exit 2 ;;
esac
# nextest is the workspace runner (.config/nextest.toml): refuse before any
# work rather than after a cold clippy, as the avf tier does for itself.
if [ "$tier" = full ] || [ "$tier" = fast ]; then
  command -v cargo-nextest >/dev/null 2>&1 || {
    echo "gate.sh needs cargo-nextest (the workspace runner): cargo install cargo-nextest --locked" >&2
    exit 2
  }
fi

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

# `git diff` compares against the index: a regenerated binding that is STAGED
# passes (the gate runs before the commit), but a file git does not track is
# invisible to it — so a binding the export created and nobody added would
# pass. `ls-files --others` is that half.
bindings_committed() {
  git diff --exit-code -- app/src/lib/bindings || return 1
  local untracked
  untracked="$(git ls-files --others --exclude-standard -- app/src/lib/bindings)"
  [ -z "$untracked" ] && return 0
  printf 'untracked binding: %s\n' $untracked
  return 1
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
# headers). The FULL workspace is in, the prover included — the `windows`
# lane runs it that way on both arms; `cargo clippy` links nothing, so
# z3-sys only emits its link flags. Not a substitute for the lane (msvc-only
# surfaces and the tests themselves still need the lane), but it turns a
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
  run "win (clippy $win_target)" cargo clippy --target "$win_target" --workspace --features proxenos-prover/smt --all-targets -- -D warnings
  # The app's desktop half, which `--workspace` leaves out. The Windows lane runs
  # its clippy, tests and docs; the docs come last here, the tests cannot run.
  run "win (app clippy desktop $win_target)" cargo clippy --target "$win_target" -p proxenos-app --features desktop --all-targets -- -D warnings
  # CI's rustdoc step, as the linux, macos and windows jobs all run it. An
  # intra-doc link to an item behind cfg(windows), cfg(unix) or a test seam
  # resolves on one target and is a broken link on another, so it fails CI
  # with every clippy green (gortyn/8.3's PR #648 lost a round to it). The
  # host build is CI's command for this host's own lane (a Mac does not see a
  # cfg(target_os = "linux") link); the gnu target stands in for the windows
  # lane, as clippy does above. Measured on a Mac (2026-10-14): both together
  # add ~3 s after an edit to a leaf crate, ~15-18 s after an edit to
  # proxenos-types, ~27 s when no doc output exists yet.
  run "win (doc host)" env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --features proxenos-prover/smt
  run "win (doc $win_target)" env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --features proxenos-prover/smt --target "$win_target"
  run "win (app doc desktop $win_target)" env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p proxenos-app --features desktop --target "$win_target"
  if [ "$failed" -ne 0 ]; then echo "GATE: FAILED (win)"; exit 1; fi
  echo "GATE: PASSED (win)"; exit 0
fi

# The `avf` tier is the opt-in macOS AVF VM suite (PROXENOS_LIVE_AVF_TESTS) that the
# default gate skips — the pre-push hook runs this when sandbox/AVF paths change, and
# it is the targeted "did I break AVF?" check. (For a FULL final validation run
# `PROXENOS_LIVE_AVF_TESTS=1 scripts/gate.sh` — the whole gate with AVF on.) AVF needs
# Apple Silicon + a non-empty embedded guest image; on other hosts the tests self-skip.
# The avf-vms nextest group bounds the host-wide concurrent-VM count.
#
# On macOS the tier runs under the mac-dev lock (tools/fleet/fleet-lock.sh,
# /tmp/proxenos-macdev.lock.d): on 2026-10-20 the pre-push hook ran this suite
# beside an AVF cost measurement holding that lock, and 15 contaminated chunks
# had to be re-run. The lock lives HERE, not in the hook, so a hand-run or a
# builder's run waits too. The tier re-execs itself through the lock with an
# argv marker (argv, so no inherited variable skips the lock);
# a run already inside the lock (a `git push` wrapped in it, whose hook lands
# here) passes straight through by fleet-lock's nesting rule. A held lock waits
# FLEET_LOCK_WAIT (default 3600 s), then exits 75 with the suite not run;
# FLEET_LOCK=0 bypasses. PROXENOS_AVF_LOCK_DIR exists for
# scripts/gate-avf-lock-table.sh; it moves the lock, so a set one is said aloud.
# The full or fast tier with PROXENOS_LIVE_AVF_TESTS set runs the same VMs, so it
# takes the same lock, for its whole run. Set to ANY value, because that is what
# the tests themselves check (`var_os(..).is_none()`): `=0` still runs the VMs.
avf_on=0
case "$tier" in
  avf) avf_on=1 ;;
  full|fast) [ -n "${PROXENOS_LIVE_AVF_TESTS+set}" ] && avf_on=1 ;;
esac
if [ "$avf_on" = 1 ] && [ "$(uname -s)" = Darwin ] && [ "${2:-}" != --under-lock ]; then
  [ -z "${PROXENOS_AVF_LOCK_DIR:-}" ] \
    || echo "gate.sh: WARNING — PROXENOS_AVF_LOCK_DIR=$PROXENOS_AVF_LOCK_DIR (a test knob) moves the lock: this run takes that one, not the mac-dev lock." >&2
  exec tools/fleet/fleet-lock.sh --lock-dir "${PROXENOS_AVF_LOCK_DIR:-/tmp/proxenos-macdev.lock.d}" \
    --name "gate.sh $tier ($PWD)" -- "$PWD/scripts/gate.sh" "$tier" --under-lock
fi
if [ "$tier" = avf ]; then
  command -v cargo-nextest >/dev/null 2>&1 || { echo "gate.sh avf needs cargo-nextest" >&2; exit 2; }
  export PROXENOS_LIVE_AVF_TESTS=1
  scripts/warm-macos-test-binaries.sh default || true
  # The proxenos-sandbox tests that touch AVF do so inside the TEST process
  # (there is no proxd to sign): the integration binary's live-VM tests and
  # the library's config-validation smoke test. Each binary needs the
  # virtualization entitlement — unsigned, the live-VM tests PARITY-SKIP and
  # the smoke test prints a plain `skipping`, and the lane reads green over
  # nothing (gortyn/3.3: the supervisor-cancellation pin was found skipping
  # this way). Sign every proxenos-sandbox test binary after the build,
  # before the run.
  avf_filter='(package(proxenos-sandbox) & test(native_macos_vm)) | (package(proxenos-daemon) & test(_live_e2e_macos)) | (package(proxenos-daemon) & test(/^ssh_e2e::g1_macos::/))'
  run "avf (build)" cargo nextest run --workspace --no-run -E "$avf_filter"
  # Listed with --workspace, like the run: a `-p proxenos-sandbox` listing
  # resolves features for that package alone and names a DIFFERENT
  # integration-<hash> binary than the workspace-unified build the run execs.
  # The lib's unit-test binary is listed under the bare package id, the
  # integration binary under `<package>::integration`; the `::bin/*` helpers
  # are not in the filter.
  sandbox_bins="$(cargo nextest list --workspace --list-type binaries-only --message-format json 2>/dev/null \
    | python3 -c 'import json,sys; b=json.load(sys.stdin)["rust-binaries"]; print("\n".join(b[k]["binary-path"] for k in ("proxenos-sandbox", "proxenos-sandbox::integration")))')"
  for sandbox_bin in $sandbox_bins; do
    run "avf (sign $(basename "$sandbox_bin"))" scripts/codesign-proxd-macos.sh "$sandbox_bin"
  done
  # Passing tests keep their output so a self-skip is visible on a green lane:
  # the sandbox arm's PARITY-SKIP, daemon-side `skipping <test>: …`, G1's
  # `skip: <test>: …`, and the direct oMLX arm's documented-limitation exit.
  # These can all return success without completing the arm's assertions.
  avf_log="$(mktemp)"
  # Where the log is kept, in gitignored target/: a push log then names, by path
  # and hash, the record of which VM tests ran and how long each took. Copied
  # after the run, so a `cargo clean` beside the suite takes nothing the skip
  # check reads. A tree git cannot read counts as dirty (2>&1).
  avf_kept="target/gate-logs/avf-$(date -u +%Y%m%dT%H%M%SZ)-$(git rev-parse --short HEAD 2>/dev/null || echo nogit)$([ -z "$(git status --porcelain 2>&1)" ] || printf %s -dirty)-$$.log"
  if cargo nextest run --workspace --success-output immediate -E "$avf_filter" >"$avf_log" 2>&1; then
    printf 'PASS  %s\n' "avf (nextest)"
  else
    printf 'FAIL  %s\n' "avf (nextest)"
    echo "----- avf (nextest) output -----"; cat "$avf_log"; echo "----- end avf (nextest) -----"
    failed=1
  fi
  avf_skips="$(grep -E 'PARITY-SKIP|^[[:space:]]*(skipping |skip: |live_macos_recipe_launch_claude_code_against_omlx: REACHED the documented )' "$avf_log" | sed -E 's/^[[:space:]]+//' | sort -u || true)"
  if [ -n "$avf_skips" ]; then
    echo "WARN  avf: $(printf '%s\n' "$avf_skips" | wc -l | tr -d ' ') skip/limitation diagnostic(s) in the filter (the affected test arms did not complete):"
    printf '%s\n' "$avf_skips" | sed 's/^/      /'
  fi
  if mkdir -p target/gate-logs && cp "$avf_log" "$avf_kept" && avf_sha="$(shasum -a 256 <"$avf_kept")"; then
    echo "avf log: $PWD/$avf_kept sha256 ${avf_sha%% *}"
    rm -f "$avf_log"
  else
    # A copy that broke off must not pass for a log; the whole one stays.
    rm -f "$avf_kept"
    echo "WARN  avf log: not kept in target/gate-logs, still at $avf_log; the verdict is the tests' own"
  fi
  if [ "$failed" -ne 0 ]; then echo "GATE: FAILED (avf)"; exit 1; fi
  echo "GATE: PASSED (avf)"; exit 0
fi

# The app's DESKTOP lane, which no other tier can see: `proxenos-app`'s GUI
# modules are behind the `desktop` feature, so `cargo clippy --workspace` never
# compiles them and `cargo nextest run --workspace` never runs their tests. The
# defect class is not "somebody edited the app" — it is a change to any type the
# app consumes: gortyn/4.3 added one field to `proxenos_recipes::HarnessRecipe`
# and broke the app's `view_to_recipe` struct literal, red on the `macos` and
# `linux-app-build` CI jobs with every local tier green. ~6 s warm, and it does
# not thrash the workspace cache (measured 2026-09-18: clippy 0 s, nextest 3 s,
# doc 2 s, frontend 1 s; the next `--workspace` clippy 1 s), which is why the
# full tier runs it rather than leaving it to a pre-push hook.
#
# The three cargo steps run through scripts/ci-app-exec.sh — byte-identical to
# the linux-app-check lane's commands. Everywhere else the shim is a plain
# exec; with RUNNER_ENVIRONMENT=self-hosted (the nightly cache refresh on the
# CI guests) or PROXENOS_CI_APP_CONTAINER=1 (a gate host with the GUI runtime
# but no -devel half: odin, docs/future/0124) it runs them in that lane's
# ubuntu-22.04 container, and the step labels say so.
#
# The frontend half needs `bun` and an installed `app/node_modules`. Missing
# either is a loud SKIP, never a silent pass and never a failure: the Rust half
# is the part that catches the compile break, and a host without bun should
# still get a usable gate. The frontend is platform-neutral, so the Mac gate
# and CI's `app` job cover it wherever it skips.
app_desktop_gates() {
  local where=""
  # KEEP IN LOCKSTEP with ci-app-exec.sh's trigger (app-gate-table.sh pins both).
  if [ "${RUNNER_ENVIRONMENT:-}" = self-hosted ] || [ "${PROXENOS_CI_APP_CONTAINER:-0}" = 1 ]; then
    where=" [ci-app container]"
  fi
  # The ts-rs drift check: the export tests below rewrite app/src/lib/bindings,
  # so a binding the author forgot to commit shows up as a dirty tree. A tree
  # with no .git of its own — remote-gate's synced copy — cannot know what is
  # committed, so there the check is narrower and says so: the regenerated
  # bindings must equal the ones synced, which catches a DTO changed without
  # regenerating. Forgot-to-commit stays with the Mac gate and CI's app job.
  local bindings_snapshot=""
  if [ ! -e .git ]; then
    bindings_snapshot="$(mktemp -d)"
    cp -R app/src/lib/bindings/. "$bindings_snapshot"
  fi
  run "app (clippy desktop)$where" scripts/ci-app-exec.sh cargo clippy -p proxenos-app --features desktop --all-targets -- -D warnings
  run "app (test desktop)$where"   scripts/ci-app-exec.sh cargo nextest run -p proxenos-app --features desktop
  run "app (doc desktop)$where"    env RUSTDOCFLAGS="-D warnings" scripts/ci-app-exec.sh cargo doc --no-deps -p proxenos-app --features desktop
  if [ -z "$bindings_snapshot" ]; then
    run "app (bindings drift)" bindings_committed
  else
    run "app (bindings drift vs synced tree)" diff -ru "$bindings_snapshot" app/src/lib/bindings
    rm -rf "$bindings_snapshot"
  fi
  local frontend_where="platform-neutral: the Mac gate and CI's app job run it"
  if ! command -v bun >/dev/null 2>&1; then
    echo "SKIP  app (frontend): bun is not installed — svelte-check + tsc + the frontend tests + the production build did not run here ($frontend_where)"
    return
  fi
  if [ ! -d app/node_modules ]; then
    echo "SKIP  app (frontend): app/node_modules is absent — run 'cd app && bun install' once ($frontend_where)"
    return
  fi
  run "app (frontend check)" bash -c 'cd app && bun run check'
  run "app (frontend test)"  bash -c 'cd app && bun run test'
  run "app (frontend build)" bash -c 'cd app && bun run build'
  # The app's pure-TS pins (app/tests/*.test.mjs, PR #632 F10): plain
  # `node:test` over TypeScript, which needs type stripping on by default
  # (Node 22.18+ on the 22 line, 23.6+ after; per the Node release notes, not
  # measured here). CI's app job runs the same files (ci.yml, "Frontend unit
  # tests").
  if node -e 'const [a,b]=process.versions.node.split(".").map(Number);process.exit((a===22&&b>=18)||(a===23&&b>=6)||a>23?0:1)' 2>/dev/null; then
    # Files named, not the directory: a bare directory argument is not
    # searched on every Node line.
    run "app (frontend unit)" bash -c 'ls app/tests/*.test.mjs >/dev/null && node --test app/tests/*.test.mjs'
  else
    echo "SKIP  app (frontend unit): needs Node 22.18+ or 23.6+ on PATH for node --test over TypeScript (CI's app job runs it and fails on a too-old Node)"
  fi
}

if [ "$tier" = app ]; then
  app_desktop_gates
  if [ "$failed" -ne 0 ]; then echo "GATE: FAILED (app)"; exit 1; fi
  echo "GATE: PASSED (app)"; exit 0
fi

# gortyn/7.2a: proxenos-factor, the Linux YubiKey helper, and (7.2b)
# proxenos-piv-card, its PIV card crate, link pcsc-lite on Linux (pcsc-sys's
# pkg-config probe, or the PCSC_LIB_DIR/PCSC_LIB_NAME hatch — README,
# "Building from source"). A box that carries neither — the self-hosted CI
# pool, whose nightly refresh runs this gate — sets PROXENOS_GATE_NO_PCSC=1:
# the workspace steps exclude those two crates, and a named SKIP says so
# (CI's hosted `factor-helper` job builds and tests them).
# Never automatic: a box that should carry pcsc-lite fails loudly instead.
#
# proxenos-prover's SMT model and its differential test sit behind its `smt`
# feature, off by default, so a plain `cargo build --workspace` needs no
# libz3. The gate turns it on (so it needs libz3) and sets
# PROXENOS_REQUIRE_SMT=1 on its test step: if the feature ever drops out of
# this array, the prover's guard test `smt_feature_is_on` fails the gate
# instead of the SMT tests going unrun.
workspace=(--workspace --features proxenos-prover/smt)
if [ "${PROXENOS_GATE_NO_PCSC:-}" = 1 ]; then
  workspace=(--workspace --features proxenos-prover/smt --exclude proxenos-factor --exclude proxenos-piv-card)
  echo "SKIP  proxenos-factor, proxenos-piv-card: PROXENOS_GATE_NO_PCSC=1 (no pcsc-lite here; CI's factor-helper job covers them)"
fi

# Every checked-in Cargo.lock resolves `--locked`. FIRST, before any cargo
# step that resolves: clippy and the spike check run without `--locked` and
# would rewrite a stale root or iroh-mesh lock before this read it. The
# out-of-workspace locks drift unseen otherwise: nothing here builds them, and
# CI's builds of them rewrite a stale lock silently. ~1.2 s warm.
run "lockfiles" scripts/check-lockfiles.sh
run "fmt"    cargo fmt --all -- --check
run "clippy" cargo clippy "${workspace[@]}" --all-targets -- -D warnings
# Every other step builds the prover WITH `smt`; this one builds it as the
# README's `cargo build --workspace` does, without it (no libz3), so a break
# of the default build cannot pass the gate unseen. CI's linux lane runs the same.
run "prover (default features: the README build)" cargo clippy -p proxenos-prover --all-targets -- -D warnings
# The ceremony tools live in `spikes/iroh-mesh`, its own workspace, so nothing
# above compiles them — and they path-depend on proxenos-ipc/-mesh. gortyn/4.1
# changed `MeshStream` and the tools stayed broken for four milestones, found
# mid-ceremony. `check`, not clippy: the spike is not held to `-D warnings`.
# Scoped to the lib + the four load-bearing targets, so a dead experiment bin
# cannot red the gate. Measured 13.5 s cold, ~1.4 s warm (its own target/).
run "spike (ceremony tools)" cargo check --manifest-path spikes/iroh-mesh/Cargo.toml \
  --lib --bin mesh-root --example verify_snapshot --example verify_grant_set --example dump_members
# The ceremony tools' pins: the composer's --mint/--adopt refusals and write
# order, and coord-publish's revocation exit, --target and --previous refusals
# and no-reload advice (future/0056 items 1 and 5). The check above only
# compiles them, so without this a later edit could undo one with every lane
# green (operator ruling grant-plane-17). An integration test makes cargo
# build every bin the package declares (for CARGO_BIN_EXE_*), so the 13
# historical harness and probe bins are `required-features = ["harness"]`
# (grant-plane-25): this builds only the lib, mesh-root and coord-publish, and
# a dead experiment bin cannot red the gate. `--bin mesh-root` runs that
# binary's own test module, where the composer door's relay pins live
# (rr-862-spike-pins-1, owed t9/60). ~2.2 s warm on mac-dev before it.
run "spike pins (ceremony tools)" cargo test --manifest-path spikes/iroh-mesh/Cargo.toml \
  --lib --bin mesh-root --test compose_mint --test coord_publish_hosted
# macOS only: pre-warm the freshly-built test binaries at bounded concurrency
# so the kernel's first-exec security assessment doesn't thrash syspolicyd
# under nextest's concurrent `--list` enumeration (a multi-minute wedge
# otherwise). No-op on every other host. See the script header for the why.
scripts/warm-macos-test-binaries.sh default || true
run "test (nextest)" env PROXENOS_REQUIRE_SMT=1 cargo nextest run "${workspace[@]}"
if [ "$tier" = full ]; then
  run "doctests"     cargo test --doc "${workspace[@]}"
fi
if [ "$tier" = full ]; then
  run "doc" env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps "${workspace[@]}"
  app_desktop_gates
fi

# Informational only (never affects exit status): CLAUDE.md loads into the
# contexts measure.py models (main, workflow, general-purpose, fork). Its shape
# is enforced by `tracker.mjs lint`, not a byte budget; 6/13 approximates the
# measured tokens-per-byte ratio (18,479/39,991, 2026-09-16).
claude_md_bytes=$(wc -c < CLAUDE.md | tr -d ' ')
echo "INFO  CLAUDE.md ${claude_md_bytes} bytes (~$((claude_md_bytes * 6 / 13)) tokens; tools/context-footprint/measure.py --claude-md for the monthly cost)"

if [ "$failed" -ne 0 ]; then echo "GATE: FAILED ($tier)"; exit 1; fi
echo "GATE: PASSED ($tier)"
