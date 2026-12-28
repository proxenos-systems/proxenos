# future/0276 — Root mode has no privileged CI lane

> **Status:** Resolved
> **Resolved:** release-readiness/T7 (2026-12-27) — by removal, not by a fix: the Linux container
> is gone ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)), and with it the
> root-only code and the test suite that this lane was to run. Root stays unsupported. The text
> below is as it was filed.
> **Kind:** limitation
> **Blocking:** Root is descoped for this release (operator ruling,
> 2026-10-15, paraphrased); this lane is part of the way back. ADR 0008 decision 2 keeps
> root "first-class (same test coverage, same invariants)" as the trustworthy
> fallback, and no CI lane runs the `native_linux` suite as root. Every root
> path (the absolute cgroupfs placement, the read-only rootfs mount, the root
> cgroup's `subtree_control` write) runs only when someone runs it by hand.
> Filed from release-readiness T7d on the operator's Q6 ruling of 2026-10-15
> (paraphrased: an accepted-risk line plus a future for the lane, naming the
> self-hosted pool as the preferred fix).
> **Trigger:** the first seat that runs proxd as root, a fix to
> `docs/future/0248`, or hosted Actions minutes freeing up.
> **Owner:** founder

## What is missing

The `native_linux` suite (`crates/proxenos-sandbox/tests/integration/native_linux.rs`)
and the daemon's live sandbox tests run rootless on every Linux lane. The
root-only code they would cover:

- the cgroupfs driver at the absolute `/proxenos/<id>` path, which writes the
  root cgroup's `subtree_control` (`oci_spec.rs`, cgroup placement);
- `build_root(.., host_uid == 0)`, the read-only rootfs mount (`oci_spec.rs`);
- the posture's root rows (`backend/host_posture.rs`), which T7d pins only in
  the pure table, plus a WARN on every root start that root mode is
  unsupported in this release.

The one root run on record failed (`docs/future/0248`).

## The preferred fix

A root job on the self-hosted guest pool (no hosted minutes): the same
`native_linux` filter run under `sudo` with the base image pinned, youki's log
captured, and the root posture's `RootModeUnsupported` WARN removed in the same
change once it passes and the operator lifts the descope. A hosted `ubuntu-latest` job with `sudo` is the
alternative; it costs Actions minutes, and the hosted kernel's AppArmor
defaults differ from the fleet's.

## Not known

- Whether the guest pool's SELinux contexts let a root youki container start
  (the pool's runner context history is in `docs/build/self-hosted-ci-runner.md`).
- Whether 0248 reproduces there.
