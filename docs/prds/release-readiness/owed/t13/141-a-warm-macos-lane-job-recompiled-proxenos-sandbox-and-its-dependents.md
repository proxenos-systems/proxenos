# owed/release-readiness/t13/141 — A warm macos-lane job recompiled proxenos-sandbox and its dependents

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-09 — the runner-cache-tidy lane (ci/nightly-runner-cache-wipe); number assigned by the orchestrator

## The gap

The `macos` job 148107331330 (#910's run 48243377794, on the self-hosted macOS runner, with a warm
`target/`) logged `Compiling proxenos-sandbox` five times, and its dependents, among them
proxenos-daemon and proxenos-app, once or more each. The cause is not established.

## Bounds

- One reading that would explain it: `crates/proxenos-sandbox/build.rs` declares
  `rerun-if-changed` on the file `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` names (build.rs:303), and the
  lane's "Provide empty prebuilt macOS guest image" step `touch`es that file fresh in
  `$RUNNER_TEMP` on every job. That reading is not tested, and #910's own diff may explain some of
  the rebuilds.
- It bounds what `nightly-cache-refresh.yml`'s `refresh-macos` warm can save: whatever rebuilds on
  every job rebuilds after the warm too.

## Candidate fix

- Read the crate fingerprint's reason on the self-hosted macOS runner
  (`CARGO_LOG=cargo::core::compiler::fingerprint=info`)
  in one warm job of a PR that does not touch proxenos-sandbox.
- If the reading holds: give the empty image a fixed mtime (`touch -t`), or a stable path outside
  `$RUNNER_TEMP`.
