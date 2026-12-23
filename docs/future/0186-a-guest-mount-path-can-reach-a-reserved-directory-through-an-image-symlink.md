# future/0186 — A guest mount path can reach a reserved directory through an image symlink

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. `check_guest_mount_path` reserves `/dev`, `/proc`
> and `/sys` at and under, compared lexically by component. It does not resolve
> symlinks in the guest image, so a path the rule admits can still name a
> reserved directory through the image. In the installed AVF rootdisk,
> `/etc/mtab` → `/proc/mounts`, `/var/run` → `/run` and `/var/lock` →
> `/run/lock`. This is one declared destination resolving elsewhere, not a
> separator split: no token or Landlock entry is forged.
> **First flagged:** PR #468's Codex review (2026-10-01, Q1). The operator ruled
> the reservation stays lexical for that PR and that the invariant says so.
> **Owner:** founder.

## What the code does

- The reservation is `RESERVED_GUEST_MOUNT_DIRS` in
  `crates/proxenos-sandbox/src/backend/mod.rs`, checked on the normal-form
  spelling. The run-dir guard separately folds `/var/run` → `/run`.
- **VM tiers:** the entrypoint mounts each spec destination inside the guest
  (`mount_one`, `crates/proxenos-agent-entrypoint/src/linux.rs`). A directory
  or tmpfs over `/etc/mtab` would target a proc file. It is expected to fail
  at boot, but that is not observed.
- **Container tier:** libcontainer resolves a mount destination inside the
  rootfs, following symlinks (`libcontainer` 0.6.0 and 0.7.0, `src/rootfs/mount.rs`). A
  regular-file Bind is supported there. Its effect on `/etc/mtab`, given the
  runtime's own procfs mount order, has not been tested.

## Options

1. **Refuse the shipped aliases.** Add the image's known symlinks into
   reserved directories to the rule, with a test that reads them from each
   built image so the list cannot drift.
2. **Resolve at mount time.** Have the guest (or the OCI translation) resolve
   the destination inside the rootfs and refuse one that lands in a reserved
   directory. This also covers an alias created by an earlier spec mount, but
   needs race-aware enforcement.

Either needs Linux evidence first: a container-tier Bind over `/etc/mtab`, and
a VM-tier tmpfs over it, each observed.
