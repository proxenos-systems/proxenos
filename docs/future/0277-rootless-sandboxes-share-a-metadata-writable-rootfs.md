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
  `MountAndLandlock` at every Landlock ABI that admits a create.
- **Deviation.** The candidate above was "our code"; the kickoff's
  pre-authorized option was an OCI `createContainer` hook. The bind uses the
  same flag-preserving primitive with no hook binary and no pin change.
- **Pins.** `a_sandbox_cannot_change_the_shared_rootfs` (sandbox A's chmod,
  chown, utime, truncate and create fail `EROFS`; sandbox B and the host see
  the file unchanged; one `/` mount, read-only), and
  `the_rootfs_refuses_xattr_and_inode_flag_writes` (setxattr and
  `FS_IOC_SETFLAGS` fail `EROFS`). Both went red, and the unit test
  `build_spec_produces_valid_minimal_spec` with them, when the verifier spliced the bind out
  on odin; `landlock_blocks_dev_create` (Landlock still enforces beneath the
  mount) stayed green.
- **Measured** on odin (rootless, kernel 7.2.9, 2026-10-17) with the state dir
  on a `/tmp` tmpfs (`nosuid,nodev`) and on a btrfs home: the native-Linux and
  daemon live suites pass with every `PROXENOS_REQUIRE_*` gate set.
- **Not closed here.** libcontainer still creates missing mount points in the
  shared image at create (`owed/release-readiness/t7/01`), and an image changed
  before this fix survives an upgrade that ships the same image
  (`owed/release-readiness/t7/02`, with the manual remedy). The entrypoint's
  exit-64 backstop no longer fires rootless, since `/` is read-only; whether a
  rootless sandbox should still refuse on a non-enforcing Landlock is an open
  operator question (T7e PR). The normative wording in `invariants.md` is
  proposed in the T7e PR, not landed.
