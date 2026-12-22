# owed/release-readiness/t7/27 — `build.rs` keeps an old agent entrypoint in the image when only a crate it is built from changes

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Before the first release tag (operator, 2026-12-21).
> **Filed:** 2026-12-21 — linux-sandbox, found while fixing `owed/release-readiness/t7/17`; number assigned by the orchestrator

## The gap

`crates/proxenos-sandbox/build.rs` builds the image that carries `proxenos-agent-entrypoint`. For the entrypoint it tells Cargo to watch two paths only: that crate's `src/` and its `Cargo.toml`. The entrypoint is also built from `crates/proxenos-proto` (a path dependency in its `Cargo.toml`), whose build script compiles the `.proto` files in the top-level `proto/`, and from the versions in `Cargo.lock`. None of these is watched, and `proxenos-sandbox` has no `[build-dependencies]` that would bring them in.

How it is reached: in a `target/` that has already built the image, change only a file in `proto/` or `crates/proxenos-proto`, or only a version in `Cargo.lock`, and build again. The script is not run again, so the image keeps the entrypoint built before the change, while proxd and the tests are built with it. This comes from reading the script; it was not reproduced.

## Bounds

- Both images built during a cargo build: the Linux base image, and the macOS guest image, whose rerun lines are the same shared block. The Firecracker and Windows guests are built outside cargo and only copied in.
- A fresh `target/` is not affected. Whether a CI or release job's restored cache keeps the script's output across such a change was not checked.
- Since `t7/17` was fixed the Linux container live tests run the image their build embeds, so they run the old entrypoint too, and that fix's test does not notice: it compares the unpacked image with the embedded one, not with the tree.
- `owed/release-readiness/t7/04` is a separate cause: an image named by a variable.

Workaround, not measured: `cargo clean -p proxenos-sandbox`, then build again.

## Candidate fix

Add rerun lines for `proto/`, for `crates/proxenos-proto` (`src/`, `build.rs` and
`Cargo.toml`) and for `Cargo.lock`. The cost: each such change
then rebuilds the image on Linux and the guest image on macOS, and `Cargo.lock`
changes often. A fix counts only if the sequence above, run in a kept
`target/`, ends with a new entrypoint in the image.
