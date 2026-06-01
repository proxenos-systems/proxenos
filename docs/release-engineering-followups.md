# Release-engineering follow-ups (pre-1.0)

These are deliberate compromises taken during 0.0.x to keep dev ergonomics
smooth. They are **not** "minor issues" in the `docs/future/` sense — each is a
known blocker that must be revisited **before a tagged release**. `CLAUDE.md`
links here rather than carrying the detail inline.

- **Memory backend gating**: `proxenos-daemon` currently links
  `proxenos-credentials` with `test-memory-backend` enabled, which means
  `--backend memory` is always usable in the daemon binary. Pre-1.0, we accept
  this for test-spawning convenience. Before release, split into a daemon-level
  `test-memory-backend` feature that flows through to proxenos-credentials, drop
  the unconditional `features = ["test-memory-backend"]` on the dep, and have
  `--backend memory` error out at runtime in release builds. See TODO comments in
  `crates/proxenos-daemon/Cargo.toml` and `crates/proxenos-daemon/src/main.rs` for
  the concrete steps.
- **macOS code-sign detection**: the daemon emits an unconditional "dev build
  keychain prompts may appear" advisory at startup (Phase 3.8). Detection of
  code-signing status from inside the binary is non-trivial; before release,
  replace this with an actual `codesign -dv` probe so signed builds don't emit a
  spurious warning.
- **`cargo-semver-checks` baseline**: the plan called for adding this as
  regression defense for the `Secret` type's no-Display/Serialize/PartialEq
  invariants. Pre-1.0 we deferred the install + CI-lane work — the four
  `compile_fail` doctests on `Secret` are doing the load-bearing work and they fire
  on every `cargo test` run, which is sufficient for now. Before release, install
  `cargo install cargo-semver-checks`, capture a baseline against the Phase 3 close
  commit, and add a CI lane on PRs touching `proxenos-credentials`. The
  compile_fail doctests stay as the primary defense; semver-checks is the
  belt-and-suspenders.
