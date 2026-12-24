# owed/release-readiness/t7/03 — bump libcontainer/libcgroups 0.6.0 → 0.7.x before release
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-10-18 — release-readiness T7e, on the operator's ruling (paraphrased: no bump now; bump before release)
> **Fixed:** PR #1041 (2026-12-23) — shipped Cargo.toml::libcontainer: libcontainer and libcgroups at =0.7.0 and oci-spec at =0.10.0, a mount source that is no folder or regular file is refused at create, and a container starts only when its first process is in its own cgroup; deviation 0.7.0 and not a later version (rr-t7-03-plan-1, owed t7/29), root mode was not run on 0.7.0 so future/0248 stays open, rootfs_ro_mount stays, the runs cited here kept their files on a tmpfs, not also on a plain file system, and the live micro-VM tests ran in CI only; pin crates/proxenos-sandbox::a_containers_limits_reach_its_cgroup, runs 20261223-202944Z-2208259-000000 MET 0/1, 20261223-202951Z-2209565-000000 MET 0/1 and 20261223-202959Z-2211865-000000 MET 0/1; pin crates/proxenos-sandbox::the_container_init_reaps_orphans_and_has_no_swap, run 20261223-203213Z-2238266-000000 MET 0/1; pin crates/proxenos-sandbox::state_written_by_libcontainer_0_6_0_still_loads, run 20261223-203006Z-2213171-000000 MET 0/1; pin crates/proxenos-sandbox::a_bind_source_is_a_folder_or_a_regular_file, runs 20261223-203012Z-2215468-000000 MET 0/1, 20261223-203032Z-2219230-000000 MET 0/1 and 20261223-203044Z-2221679-000000 MET 0/1; pin crates/proxenos-sandbox::a_single_socket_file_is_refused_as_a_bind_source, runs 20261223-203018Z-2216738-000000 MET 0/1, 20261223-203020Z-2216925-000000 MET 0/1 and 20261223-203041Z-2221492-000000 MET 0/1; pin crates/proxenos-sandbox::a_container_starts_only_in_its_own_cgroup, runs 20261223-203049Z-2222980-000000 MET 0/1 and 20261223-203126Z-2230042-000000 MET 0/1; pin crates/proxenos-sandbox::a_container_that_is_not_started_leaves_nothing, runs 20261223-203059Z-2225245-000000 MET 0/1, 20261223-203102Z-2225439-000000 MET 0/1, 20261223-203114Z-2227740-000000 MET 0/1, 20261223-203136Z-2231345-000000 MET 0/1 and 20261223-203149Z-2233655-000000 MET 0/1; pin crates/proxenos-sandbox::a_sent_kill_does_not_prove_the_init_gone, run 20261223-203205Z-2235973-000000 MET 0/1; applies when the opt-in Linux container tier runs a sandbox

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
