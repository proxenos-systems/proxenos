# future/0277 — Rootless sandboxes share one rootfs whose metadata any of them can change

> **Status:** Open
> **Kind:** defect
> **Severity:** medium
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
