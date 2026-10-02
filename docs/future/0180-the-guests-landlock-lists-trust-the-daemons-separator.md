# future/0180 — The guest's Landlock lists trust the daemon to keep `:` out of a path

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. Every guest mount path is now refused at the
> create doors if it holds a `:`, whitespace, `"`, a control character or a
> non-ASCII character, or is not in normal form (`check_guest_mount_path`).
> The registry door and each backend's own `create` both run it, and so do the
> recipe writer and launch doors. The guest's side still trusts that: the entrypoint splits
> `PROXENOS_LANDLOCK_{RO,RW}_PATHS` on `:` and arms whatever entries come out.
> A future daemon path that builds a spec without crossing a door would bring
> back the HIGH-1 shape (`/x:/` → landlock RW on `/`) with nothing in the guest
> to catch it.
> **First flagged:** the guest-path-validation security PR (2026-10-01), which
> fixed HIGH-1 and HIGH-2 of the #459 `/tmp`-lens review at the doors and
> deferred the defence in depth to this item.
> **Owner:** founder.

## What the code does

- The daemon joins each Landlock list on `:` in two places:
  `oci_spec::join_paths_colon` (the container tier's OCI env) and
  `cmdline::landlock_env_tokens` (the Firecracker guest's `proxenos.env.<i>`
  literal).
- The entrypoint splits each list on `:`, drops empty entries, and opens a
  `PathFd` for every entry that remains (`apply_landlock_from_env`,
  `crates/proxenos-agent-entrypoint/src/linux.rs`).
- Nothing in the guest checks that an entry is one the daemon meant. Since the
  guest-path PR, the daemon emits no `:` inside an entry, because every door
  refuses such a path first.

## Why this was not done in that PR

Both remedies change the guest half, and every guest image carries its own
copy of the entrypoint: the container base image, the Firecracker rootdisk, the
AVF image and the HCS VHDX. A guest-side check that refuses wrongly makes the
entrypoint exit 64, and then no sandbox boots on that tier. Only live boots on
all four tiers could prove the check right, and the PR's evidence plan did not
include them.

## What would close it

Prefer the first remedy. It catches a forged entry whatever the encoding.

1. **The guest refuses an RW entry that is not a mount root.** Every
   legitimate RW entry is a separate mount: a spec tmpfs, a writable Bind or
   9p share, or the run directory's tmpfs or control bind. An entry that
   resolves to the rootfs itself (`/`, `/usr`, …) is never legitimate, so a
   forged one could be refused before the ruleset is created. This needs a
   measurement of how each tier's mounts present (`statx` `STATX_ATTR_MOUNT_ROOT`
   or an `st_dev` comparison) and a live boot per tier.
2. **An encoding that cannot collide.** For example, percent-encode `%` and
   `:` inside each entry (the result must also stay whitespace-free for the
   Firecracker command line). Daemon and entrypoint then change together. That
   lockstep is safe while each image embeds the entrypoint it was built with,
   but it is a guest-protocol change all the same.

Either one would have its own discriminating test: a list with a forged `/`
entry fails closed in the guest.
