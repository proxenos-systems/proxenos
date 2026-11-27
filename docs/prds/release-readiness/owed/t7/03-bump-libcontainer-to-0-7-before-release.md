# owed/release-readiness/t7/03 — bump libcontainer/libcgroups 0.6.0 → 0.7.x before release
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T7; REL-9): Nothing fails for a user today (T7e's own read-only bind
> covers the rootless case); the item's body already names RELEASE as the owning gate, and without
> the bump the release ships the `=0.6.0` pin whose root remount fails in a user namespace and
> root mode (future/0248, Open) stays unmeasured against the fix. Pins re-read at
> `Cargo.toml:238-239`, still `=0.6.0` (rr-owed-gates-1117-1).
> **Filed:** 2026-10-18 — release-readiness T7e, on the operator's ruling (paraphrased: no bump now; bump before release)

## The gap

The workspace pins libcontainer and libcgroups at `=0.6.0` (registry crates,
`Cargo.toml:239-240`, not vendored). 0.6.0's `root.readonly` remount is a bare
`MS_RDONLY | MS_REMOUNT | MS_BIND` (`process/init/process.rs:188-201`), which
EPERMs in a user namespace on a source with locked `nosuid`/`nodev`. T7e works
around it rootless with its own read-only bind (`oci_spec::rootfs_ro_mount`,
future/0277). 0.7.0 (2026-07-25) restates the current flags from
`statfs("/")` in that remount (`process/init/process.rs:201-225` in 0.7.0), the
fix runc carries, and is the likely fix for future/0248 (root mode; untested).

The owning gate is RELEASE (the operator expects the bump before release).

## Bounds

- A pin bump is a security review (CLAUDE.md), and this one is wide: 33 files
  differ under `src/`; new `container/mount_validation.rs`, `validator.rs`,
  `container_criu.rs`; `libcgroups 0.6.0→0.7.0`, `oci-spec 0.9.0→0.10.0` (the
  workspace's own oci-spec pin moves with it, an API ripple through
  `oci_spec.rs`), `netlink-packet-route 0.26→0.31`, `procfs 0.17→0.18`,
  `rust-criu 0.4→0.6.1`, `protobuf =3.2.0` dropped.
- After the bump, `rootfs_ro_mount` may be replaceable by `root.readonly` in
  both modes; that is a separate, measured change (the bind keeps working
  either way).
- Write-up: the T7e builder report (PR body, "The newer libcontainer").

## Candidate fixes

- Bump both pins to the latest 0.7.x, re-run the native-Linux and daemon live
  suites on both filesystem classes (a `/tmp` tmpfs and a plain fs), and
  re-measure root mode against future/0248.
