---
name: testing
description: How to run Proxenos's tests correctly — cargo-nextest with the serial-sandboxes group, the separate doctest gate, full-crate (not --lib) runs, the macOS VM-concurrency knob, and the env-var/codesign gates for the live sandbox & AVF VM tests. Use whenever running, writing, or debugging tests in this repo.
---

# Running Proxenos tests

## The acceptance gate
Run `scripts/gate.sh` (or `/gate`): fmt, clippy, `cargo nextest run --workspace`,
`cargo test --doc --workspace`, and `cargo doc -D warnings`. Never claim green
without `GATE: PASSED`.

`scripts/gate.sh fast` is the inner-loop tier — fmt + clippy + nextest only
(skips the doctest + `cargo doc` gates) for quick iteration during a change. A
commit must still pass the FULL gate (`scripts/gate.sh`, no arg). The
live/devbox/AVF tests are a separate manual tier (see "Live sandbox / VM tests"
below); they are env-gated and not part of either `gate.sh` tier.

## nextest + serialization (load-bearing)
- Runner is cargo-nextest (`cargo install cargo-nextest --locked`, or
  `taiki-e/install-action` in CI). Config: `.config/nextest.toml`. CI uses
  `--profile ci` (adds one retry + JUnit).
- The Linux real-container test binaries are pinned to the `serial-sandboxes`
  group (`max-threads = 1`) so they never create containers concurrently:
  concurrent rootless dbus scope creation wedges ~1-in-6 runs
  (`docs/future/0009`). nextest runs binaries in parallel by default, so this
  cross-binary serialization is required — the in-file mutexes only serialize
  within one binary. **If you add a new test binary that creates a real Linux
  sandbox, add its `binary(...)` to BOTH override filters in
  `.config/nextest.toml`.**
- macOS AVF binaries are deliberately NOT in the group — they fan out. Within a
  binary, concurrency is bounded by `crates/proxenos-daemon/tests/common/mod.rs`
  (`PROXENOS_TEST_VM_CONCURRENCY`, default 4 on macOS; pinned to 1 on Linux for
  the dbus reason above). Raise it on a high-RAM Mac to parallelize the live
  suite further.
- Plain `cargo test --workspace` also works without nextest: it runs binaries
  one-at-a-time and each hazard binary has an in-process guard. Keep those
  guards — they are the non-nextest correctness path.
- **macOS: the gate warms the test binaries first**
  (`scripts/warm-macos-test-binaries.sh`, invoked by `gate.sh` + the `macos` CI
  job; no-op elsewhere). Without it, nextest's concurrent `--list` of ~40 cold
  ~165 MB binaries thrashes `syspolicyd`'s one-time first-exec security
  assessment and the list phase wedges for **minutes** — this is NOT stuck
  processes, so `pkill -9 -f target/debug/deps` + retry does **not** help.
  Tunables: `PROXENOS_WARM_JOBS` (default 3), `PROXENOS_WARM_TIMEOUT` (20 s).
  Full root cause + the deferred binary-size fix: `docs/future/0024`.

## Always run the full crate, never just --lib
`--lib` skips `tests/*.rs` integration tests (counts, seeds, e2e) and has bitten
CI before. Run the full crate or `cargo nextest run --workspace`.

## Doctests are not run by nextest
The executable `compile_fail` structural-defense doctests
(`proxenos-credentials/src/secret.rs`, `proxenos-capabilities/src/pass.rs`) only
run under `cargo test --doc`. The gate runs it separately — keep it.

## Live sandbox / VM tests (mostly self-skipping)
- Linux libcontainer tests self-skip without unprivileged user namespaces +
  cgroup v2. On Ubuntu CI:
  `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0` first. A
  prebuilt rootfs can be supplied via `PROXENOS_PREBUILT_BASE_IMAGE`.
- macOS AVF tests self-skip unless the embedded guest image is non-empty AND the
  test binary is codesigned with the `com.apple.security.virtualization`
  entitlement. To run for real: build with a valid
  `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE`, ad-hoc-sign via
  `scripts/codesign-proxd-macos.sh` (the daemon e2e harness signs proxd
  automatically; sign the standalone `native_macos_vm` binary yourself), then run
  it. CI points the env var at an empty file so AVF tests self-skip.
