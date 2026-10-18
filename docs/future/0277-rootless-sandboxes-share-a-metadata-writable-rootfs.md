# future/0277 — Rootless sandboxes share one rootfs whose metadata any of them can change

> **Status:** Resolved
> **Kind:** defect
> **Severity:** medium
> **Resolved:** release-readiness/T7e (2026-10-18) — a rootless sandbox's
> rootfs is a read-only mount (a recursive `ro` bind onto `/`); in-sandbox
> code can no longer change the shared image. Measured on odin.
> **Blocking:** **Gate RELEASE** of the release-readiness PRD (Appendix B, so
> REL-9 covers it). On the default rootless container tier, a sandbox can
> change the mode, owner, times or xattrs of any file on the shared base
> image, for every later sandbox, until the image is re-unpacked. Filed from
> release-readiness T7d on the operator's ruling of 2026-10-15 (paraphrased:
> file it as release-blocking).
> **Trigger:** the next release-readiness session after T7d (operator,
> 2026-10-15); the release.
> **Owner:** founder

## What is wrong

- **The rootfs is shared.** Every rootless container sandbox gets one rootfs:
  the base-image directory `<state_dir>/base-image` (`base_image.rs`
  `rootfs_path`), owned by proxd's user, with no overlay or per-sandbox copy.
- **Landlock is its only read-only layer.** A rootless daemon cannot mount it
  read-only (youki's bare remount EPERMs in a user namespace,
  `invariants.md`), so the entrypoint's Landlock ruleset is the only layer.
  Its read-only rule grants `Execute | ReadFile | ReadDir`
  (`proxenos-agent-entrypoint` `linux.rs`).
- **Landlock cannot restrict metadata writes.** The kernel's Landlock
  documentation lists `chmod`, `chown`, `setxattr` and `utime` among the
  actions Landlock cannot restrict, at every ABI to date.
- **The writer passes the owner check.** Container uid 0 maps to proxd's user,
  who owns the files.

So a sandbox can, for example, `chmod 000 /bin/sh`, and every later sandbox
inherits it: a cross-sandbox integrity and denial-of-service gap. Data writes,
creates, unlinks, renames and (ABI ≥ 3) `truncate()` are denied. A root daemon
would deny these with the read-only mount, but root is unsupported for this
release.

Every rootless start's posture line names it in its guarantee text
(`Guarantee::Landlock`, `backend/host_posture.rs`), not as a WARN, which would
fire on every healthy host (operator, 2026-10-15). `invariants.md`'s "full
parity with mount-RO" sentence is wrong. Its correction is an open operator question (T7d PR).

## Candidate fixes (unverified)

- **A read-only bind of the rootfs that keeps the source mount's locked
  flags,** or `mount_setattr(MOUNT_ATTR_RDONLY)`, which adds a flag instead of
  remounting, applied inside the container's mount namespace before pivot.
  libcontainer 0.6.0's own remount is a bare `MS_RDONLY | MS_REMOUNT |
  MS_BIND` (`process/init/process.rs`). The same mechanism is the likely cause
  of `docs/future/0248`.
- **A per-sandbox copy or overlay of the image:** isolates the damage instead
  of preventing it.

## Measurement (odin, rootless, 2026-10-15)

Host: odin, kernel 7.2.9 (Fedora 44 Kinoite base), proxd's uid 1000.

**The gap, live.** Two rootless youki sandboxes shared one base image.
- In sandbox A, as container root: `chmod 000 /etc/debian_version` succeeded,
  and so did `touch -d 2000-01-01` on it.
- An append and an unlink of it were denied (Landlock).
- Sandbox B then saw mode `0` and the 2000-01-01 mtime, and could not `cat`
  the file.

**The fix's mechanism.** Measured in an unprivileged user + mount namespace
(uid map `0 1000 1`), on a bind of a directory:

| The bind's source | libcontainer's bare `MS_RDONLY \| MS_REMOUNT \| MS_BIND` | the source's locked flags re-stated | `mount_setattr(MOUNT_ATTR_RDONLY)` |
|---|---|---|---|
| a plain filesystem (home) | ok | ok | ok |
| `/tmp` (tmpfs `nosuid,nodev`) | EPERM | ok | ok |

Each read-only result denied `chmod`, `utime` and writes with `EROFS`. So a
rootless sandbox CAN get a read-only rootfs mount, and the claim that a rootless
daemon cannot mount-RO its rootfs holds only where the source carries locked
flags. The fix is a design change (where the remount happens: youki's own init,
an OCI bind with `ro`, or our code), still unmeasured end to end.

## Resolution (release-readiness T7e, 2026-10-18)

- **What shipped.** For a rootless daemon, `oci_spec::build_spec` appends one
  backend-internal OCI mount, last in the list: a recursive bind of the rootfs
  onto `/` with `ro` (`rootfs_ro_mount`). libcontainer 0.6.0 performs every bind
  as `open_tree` + `mount_setattr` + `move_mount`, and `mount_setattr` only adds
  the read-only flag, so the bind holds where youki's own `root.readonly`
  remount EPERMs (a source with locked `nosuid,nodev`). `root.readonly` stays
  off rootless; root mode is unchanged. The rootless posture now reads
  `MountAndLandlock` at every Landlock ABI that admits a create. A rootless
  sandbox still exits 64 on a non-enforcing Landlock: the daemon sets
  `PROXENOS_LANDLOCK_REQUIRED=1` (operator, 2026-10-18).
- **Deviation.** The candidate above was "our code"; the kickoff's
  pre-authorized option was an OCI `createContainer` hook. The bind uses the
  same flag-preserving primitive with no hook binary and no pin change
  (accepted by the operator, 2026-10-18).
- **Pins, each proved red by the verifier's splice on odin:**
  - bind removed: `a_sandbox_cannot_change_the_shared_rootfs` (one `/`, read
    only; with that check also removed, chmod, chown and utime SUCCEED and
    the pin still goes red), `the_rootfs_refuses_xattr_and_inode_flag_writes`
    and `build_spec_produces_valid_minimal_spec` red;
  - bind moved first: only `build_spec_produces_valid_minimal_spec` pins
    "last" (the live pin stays green, since every fixture mount point exists
    in the image);
  - Landlock not applied (a repacked image with the spliced entrypoint):
    `landlock_blocks_dev_create`, `landlock_blocks_proc_write` and
    `landlock_blocks_proc_truncate` red (the create, write-open and truncate
    succeed), the EROFS pins green;
  - the rootless refusal: `a_non_enforcing_landlock_is_refused_where_required_or_writable`
    and `only_a_rootless_spec_requires_landlock` red. Unit pins only: a host
    with Landlock cannot reach `NotEnforced` live.
- **Measured** on odin (rootless, kernel 7.2.9, 2026-10-17/18) with the state
  dir on a `/tmp` tmpfs (`nosuid,nodev`) and on a btrfs home: the native-Linux
  and daemon live suites pass with every `PROXENOS_REQUIRE_*` gate set. The
  live suites run the entrypoint baked into the prebuilt base image; the new
  entrypoint ran live once, in the verifier's repacked image (green).
- **Fixed here too.** An image changed before this fix is replaced on the
  T7e upgrade (`owed/release-readiness/t7/02`): the release's image changed, so
  every host re-unpacks, and the wipe runs after the native reconcile's
  kill pass over the restart survivors it can identify and first restores
  owner access to any directory a sandbox locked (residuals in t7/02).
- **Not closed here.** libcontainer still creates missing mount points in the
  shared image at create (`owed/release-readiness/t7/01`); the libcontainer
  0.7.x bump (`owed/release-readiness/t7/03`).
