# owed/release-readiness/t7/17 — the container live tests can pick a stale base image from `target/`
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (T7; REL-9; bears on REL-3): No user meets it directly: the Linux
> live tests can unpack an older image than the build embeds, so a green Linux lane at the release
> cut may never have run the tree's entrypoint, which carries security behaviour (the
> Landlock-required refusal, per-exec signals). The scan is unchanged
> (`crates/proxenos-sandbox/tests/integration/native_linux.rs:100-124`, first match in directory
> order), and CI's `linux` job still sets no image variable and can run on a self-hosted runner
> with a kept `target/` (`.github/workflows/ci.yml:247`). Rated medium in the item
> (rr-owed-gates-1117-1).
> **Filed:** 2026-10-21 — release-readiness odin-gate-cache (the trace of #699's odin red)

## The gap

The native-Linux live tests do not run the base image their own build
embeds. `locate_rootfs_tarball()`
(`crates/proxenos-sandbox/tests/integration/native_linux.rs`) takes
`PROXENOS_PREBUILT_BASE_IMAGE` when it is set to an existing file; otherwise it returns the FIRST
`proxenos-base-image.tar.zst` it finds under
`target/{debug,release}/build/proxenos-sandbox-*/out/`, in directory order.
A warm `target/` keeps one such dir per build configuration, and a dir no
current build touches is never refreshed. So the tests can unpack an image
from an older build, with an older `proxenos-agent-entrypoint`, while the
binary under test is current.

## Measured (2026-10-21, odin)

A tree whose `target/` was copied from the fleet gate's held three such dirs.
Directory order returned first the one whose tarball was the fleet gate's
2026-10-14 cached image (`7c9d5b5c…`, copied in, by inference, by an earlier
build with `PROXENOS_PREBUILT_BASE_IMAGE` set); the tree's own image (`f4a607b9…`) was
in the other two. With the variable unset, `native_linux::exec_caller_stop`
failed there (stop → return 10.003 s, two runs) and passed in a fresh export
of the same commit (0.29–0.30 ms). Run against the tree's image named
explicitly, the same stale-tree test binary passed (0.36–0.55 ms): the binary
was never the cause. The 2026-10-20 diagnosis before this found the code and
the embedded image identical between the red and green trees, the
environment different only in the working and target directories, and
feature unification not decisive; the per-arm table is in
`owed/release-readiness/t7/04`.

## Bounds

- Any warm `target/` that has built `proxenos-sandbox` under more than one
  configuration (a `PROXENOS_PREBUILT_BASE_IMAGE` build, another feature set
  or profile): a developer checkout, the fleet gate's tree, and, unmeasured, a
  persistent self-hosted CI runner, whose warm in-tree `target/` is its cache
  (`.github/workflows/ci.yml`, the `linux` job). Whether CI's runners hold
  more than one such dir was not checked, nor whether the hosted lane's
  restored `rust-cache` keeps these build-script dirs.
- Both directions: a false red (as measured) and a false green (an entrypoint
  regression the tests never run).
- A `target/` that has built `proxenos-sandbox` under one configuration has
  one dir and picks its own image (the fresh export measured: one dir).
- Rated medium, like `t7/05` and `t7/09`: on a warm-target CI runner it could
  hide a regression in the entrypoint, which carries security behaviour (the
  Landlock-required refusal, per-exec signals).
- Records whose odin container passes ran `remote-gate` with the image
  "built from the tree" (`results/T7g.jsonl`, `results/T13c.jsonl`) did not
  record the gate tree's candidate dirs. Their passes on tests that need
  #690's entrypoint rule out an image older than it (the measured 10 s
  failures, `t7/04`); which build's image ran is not recorded. The records
  are pinned and not edited.
- Independent of `owed/release-readiness/t7/04`: fixing the fleet gate's
  cached image leaves this; fixing this leaves the fleet gate's pin.

## Candidate fixes (unverified)

- Have the fixture unpack the image its library embeds instead of scanning
  `target/`, for example through
  `proxenos_sandbox::base_image::unpack_if_needed(state_dir)`, which unpacks
  `BASE_IMAGE_TARBALL` to `rootfs_path(state_dir)` (the `base-image` dir the
  fixture inflates into today). It is not a drop-in: it sets the daemon's
  modes and writes `.hash`, and the variable would then act only at build
  time, so naming a tarball at test time (t7/04's per-arm method) would need
  its own hook.
- Short of that, refuse (or loudly name) more than one candidate, or pick the
  one whose hash matches `proxenos_sandbox::base_image::embedded_hash()`.
