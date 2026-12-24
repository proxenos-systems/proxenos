# owed/release-readiness/t7/27 — `build.rs` keeps an old agent entrypoint in the image when only a crate it is built from changes

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Before the first release tag (operator, 2026-12-21).
> **Filed:** 2026-12-21 — linux-sandbox, found while fixing `owed/release-readiness/t7/17`; number assigned by the orchestrator
> **Fixed:** PR #1053 (2026-12-23) — shipped crates/proxenos-sandbox/build.rs::ENTRYPOINT_INPUTS; deviation the root Cargo.toml is watched too, and most changes to it or to Cargo.lock rebuild an image that does not change; pin proxenos-sandbox::the_build_script_watches_every_input_of_the_entrypoint; run 20261224-013942Z-31480-000000 MET 0/1; applies when a build makes the Linux base image or the macOS guest image itself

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

**Shipped in PR #1053.** The build script watches one list: the entrypoint's `src/` and `Cargo.toml`, the three paths of `crates/proxenos-proto`, `proto/`, `Cargo.lock` and the root `Cargo.toml`. The last is an addition, because it holds the version ranges and features of the entrypoint's dependencies.

**The sequence above, run on a Mac on 2026-12-23** in one kept `target/` with real guest images, each entrypoint read out of the image and compared with the same sources compiled directly (the table is in the PR's body). Before the fix, a changed field number in `proto/sandbox_control.proto` made no new image and left the old entrypoint in it, which corrects "it was not reproduced" above. With the fix, that change, the change taken back, one in `crates/proxenos-proto/src/lib.rs` and one of `libc` in `Cargo.lock` each made one new image with the entrypoint that belongs to it.

**Not shown.** `crates/proxenos-proto/build.rs`, its `Cargo.toml` and the root `Cargo.toml` are held by the unit test only. The Linux base image was not measured; its rerun lines are the same block of the script. Nothing notices a new path dependency of the entrypoint that nobody adds to the list.

**CI, by reading:** the hosted jobs' cache does not keep the workspace's own crates, so the script always runs there. The self-hosted Linux machines keep `target/`, but a changed entrypoint already ran the script again there: the Firecracker guest is built in each run, and its archive's name, a watched variable, changes with the entrypoint. Release and bundle jobs take images built in the same run.
