# future/0248 — Root-mode container create fails on odin at youki's exec stage (unverified beyond a sudo-run test)

> **Status:** Resolved
> **Resolved:** release-readiness/T7 (2026-12-27) — by removal, not by a fix: the Linux container
> is gone ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)). Whether a real
> root-run proxd would have hit this was never found out. The text below is as it was filed.
> **Kind:** defect
> **Severity:** low
> **Blocking:** Nothing today: no known seat runs proxd as root (odin's dogfood
> proxd and CI's self-hosted lane are rootless). It matters for ADR 0008's
> root fallback and its pre-release degraded-host warn/ack step. Filed from
> release-readiness T7b on the operator's ruling of 2026-10-13 ("let's do the
> future"); whether a real root-run proxd hits it, and whether `main` does, is
> not known.
> **Trigger:** the pre-release degraded-host step (ADR 0008), the first seat
> that runs proxd as root, or the next attended root-mode run.
> **Owner:** founder

## What was seen

On odin (Bazzite, kernel 7.2.8), the operator ran the container live test
`native_linux::the_container_init_reaps_orphans_and_has_no_swap` as root
(`sudo`, this branch's test binary, the branch base image pinned). Container
create failed:

    libcontainer create: failed to create container: exec process failed
    with error error in executing process : failed syscall

A build of the same branch with future/0181's swap line spliced out failed
identically, so that change is not the cause. The same test passes rootless
on the same host, and the Firecracker live arm passed as root in the same run.

## Not known

- Whether a real root-run proxd fails the same way, or this is an artifact
  of running the test binary under `sudo` (root's environment, SELinux labels
  on a root-created container under `/tmp`).
- Whether `main` fails the same way.
- Which syscall fails: the test does not capture youki's debug output.

## The smallest next step

One attended run of the same test against a `main` build with youki's
logging captured (a tracing subscriber in the test, or a real root proxd's
log). If `main` fails too, it predates T7b; then a real root proxd's
container create decides whether the fallback is broken or the test harness is.

## T7d findings (2026-10-15)

Read from the code, not from a root run:

- **Not the cgroup driver.** libcontainer 0.6.0 forces `systemd_cgroup`
  whenever a user namespace is configured (`container/builder_impl.rs`), and
  root containers do get one (`oci_spec.rs` `build_linux`). But libcgroups
  picks the cgroupfs v2 manager for any ABSOLUTE cgroups path
  (`common.rs` `create_cgroup_manager_with_root`), and root's path is
  `/proxenos/<id>`.
- **A root proxd serves root clients only.** The IPC listener refuses a peer
  whose uid is not the daemon's (`proxenos-ipc` `listener.rs`, `verify_uid`),
  so the app, the CLI and every harness would run as root too. A root system
  unit also has no Secret Service bus for the credential broker and no
  `XDG_RUNTIME_DIR`. The root fallback is "the whole seat runs as root", not
  a unit swap (`docs/architecture/linux-packaging.md`, "Root mode: UNSUPPORTED in this
  release").
- **Root is descoped for this release** (operator ruling, 2026-10-15,
  paraphrased), so the attended root run this note asked for is not owed.
  Root postures WARN that root mode is unsupported, at every daemon start and
  in `proxenos-doctor sandbox --mode root`, citing this note. This note and
  `docs/future/0276` (the lane) stay Open as the way back. Remove that residual
  when a root run passes.
- **Likely cause (a hypothesis, unmeasured):** libcontainer remounts `/` for
  `root.readonly` with a bare `MS_RDONLY | MS_REMOUNT | MS_BIND`
  (`process/init/process.rs`) inside the container's user namespace, where
  `nosuid`/`nodev`/atime on the source mount are locked. That is the same
  EPERM `invariants.md` records for rootless, and this run's bundle sat under
  `/tmp` (tmpfs `nosuid,nodev`). **Mechanism measured rootless on odin
  (2026-10-15):** inside an unprivileged user + mount namespace, that bare
  remount of a bind EPERMs when the source is `/tmp` (tmpfs `nosuid,nodev`)
  and succeeds on a plain filesystem. Re-stating the locked flags, or
  `mount_setattr(MOUNT_ATTR_RDONLY)`, succeeds on both (`docs/future/0277`,
  "Measurement"). The root run itself was not repeated, since root is
  descoped.

## 0.7.0 (2026-12-23, owed/release-readiness/t7/03)

libcontainer is pinned at 0.7.0 now. Its root remount restates the current flags
of the mount (`statfs("/")`, `process/init/process.rs`), which is the way out that
the hypothesis above names. **No root run has been made on 0.7.0**, so this note
stays Open: the likely cause is gone from the code, and nothing shows yet that a
root create works.
