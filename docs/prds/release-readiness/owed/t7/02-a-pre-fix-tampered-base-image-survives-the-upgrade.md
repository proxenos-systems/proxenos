# owed/release-readiness/t7/02 — a base image tampered before the fix survives the upgrade
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Filed:** 2026-10-17 — release-readiness T7e builder (adversarial design read)

## The gap

Before T7e, a rootless sandbox could chmod, chown, retime or set xattrs on any
file in the shared base image (future/0277). The fix stops new changes, but it
does not repair an image changed before the upgrade: `unpack_if_needed`
(`crates/proxenos-sandbox/src/base_image.rs:104-131`) re-unpacks only when the
embedded archive's hash differs from the `.hash` sentinel on disk, so a release
that ships the same image keeps the tampered copy.

A second effect: if a sandbox ran `chmod 000` on a DIRECTORY in the image, the
re-unpack's `remove_dir_all` (run as the daemon's uid) fails with `EACCES` on
the next image change, and the unpack errors. The daemon treats that as fatal
(`crates/proxenos-daemon/src/main.rs:258-259`, `unpack bundled base image`), so
proxd does not start.

The T7e release itself ships a changed image: its entrypoint changed (the
`PROXENOS_LANDLOCK_REQUIRED` refusal), and the entrypoint binary is inside the
embedded archive (`assets/base-image/Containerfile:148`). So upgrading to it
re-unpacks once. That discards earlier file changes, but it also reaches the
directory case on the first start. Measured with std's `remove_dir_all` (macOS,
2026-10-18; std's Linux path is the same open/read/unlink walk): a directory
without owner read fails with `EACCES`, as does a non-empty one without owner
write or search; a `000` file does not.

## Bounds

- Only hosts where a sandbox actually tampered with the image before the fix
  (rootless container tier). A fresh install is unaffected.
- The re-unpack failure needs a directory left without owner read, or a
  non-empty one without owner write or search; a file's mode does not block
  `remove_dir_all`. On the T7e upgrade it stops proxd from starting until the
  operator runs the remedy.

## Candidate fixes (unverified)

- Force one re-unpack on the first start of the fixed release (a sentinel
  format change). This is a repair path for an old stored state, so it is
  permanent mechanism under the plan template's Warrant: the operator's call.
- Make the wipe robust: restore owner `rwx` on directories before
  `remove_dir_all`.
- Tell operators in the release note to re-unpack: stop proxd, run
  `chmod -R u+rwX <state_dir>/base-image` (a `chmod 000` directory would
  otherwise stop the delete), delete that directory, start proxd. The
  operator chose this one (2026-10-18, paraphrased: a release-note remedy,
  no forced re-unpack); the T7e changelog fragment carries it.
