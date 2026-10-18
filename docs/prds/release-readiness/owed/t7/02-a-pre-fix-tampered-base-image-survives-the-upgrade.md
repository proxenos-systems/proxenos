# owed/release-readiness/t7/02 — a base image tampered before the fix survives the upgrade
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Filed:** 2026-10-17 — release-readiness T7e builder (adversarial design read)
> **Fixed:** #682 (2026-10-18) — the wipe in `unpack_if_needed` first restores owner `rwx` on every directory (`restore_owner_dir_access`, never following a symlink), the daemon runs it only after the native reconcile's kill pass over the restart survivors it can identify, and T7e's changed image re-unpacks every upgraded host; deviation: the robust wipe and the reorder in place of the release-note remedy first ruled, and no forced re-unpack (operator rulings, 2026-10-18); pinned by `a_locked_tree_re_unpacks` (red without the repair; defers as root, and fails there under `PROXENOS_REQUIRE_LIVE_SANDBOX`) and `the_wipe_leaves_a_symlinks_target_untouched` (red when the walk follows symlinks: both no-follow guards removed; either alone stays green), each under a verifier splice on odin; the order is pinned only by `main_wipes_the_base_image_after_the_native_reconcile`, a source-order pin and not a behavioural proof (red with the unpack moved back before the native reconcile, a verifier splice on odin and the Mac); no live pin is possible for it; residuals: an unidentifiable survivor, and an entry the daemon's user cannot chmod (both fail-closed).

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
(`crates/proxenos-daemon/src/main.rs`, the `unpack bundled base image`
context), so proxd does not start.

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
  `remove_dir_all`.
- A sandbox that survives the daemon restart (by design: its scope outlives
  proxd, and reconcile kills it) could re-lock a directory DURING the wipe, if
  the wipe ran first: the walk and `remove_dir_all` are two passes.

## Candidate fixes (unverified)

- Force one re-unpack on the first start of the fixed release (a sentinel
  format change). This is a repair path for an old stored state, so it is
  permanent mechanism under the plan template's Warrant: the operator's call.
- Make the wipe robust: restore owner `rwx` on directories before
  `remove_dir_all`.
- Tell operators in the release note to re-unpack: stop proxd, run
  `chmod -R u+rwX <state_dir>/base-image` (a `chmod 000` directory would
  otherwise stop the delete), delete that directory, start proxd. The
  operator first chose this one (2026-10-18, paraphrased: a release-note
  remedy, no forced re-unpack), then, once the T7e upgrade was found to
  reach the directory case itself, the robust wipe in its place (2026-10-18).

## Resolution

T7e ships the robust wipe, and moves the base-image unpack to just after the
native reconcile (`main.rs`), so reconcile's kill pass over the restart
survivors (cgroup-scoped SIGKILL, best effort: it does not wait for the
deaths) runs before the walk. Its own changed image makes every upgraded host re-unpack once: a release build builds the
image from the tree, the entrypoint binary is inside the archive
(`assets/base-image/Containerfile:148`), and the entrypoint changed. So a
tampered copy is replaced with no operator step on every host but the
residuals below. Nothing in code can pin a
fact about the previous release's bytes; `results/T7e.jsonl` records the hash
pair measured on odin: the live seat's `.hash` (proxd 0.28.2) and the
archive hash of a release-style build of this branch. Nothing new can be
tampered with after the read-only rootfs mount, so the "same image" case has no
remaining input.

Residuals, each fail-closed (proxd does not start; the changelog's fallback
line covers both), filing no owed item:
- A survivor reconcile cannot identify (its libcontainer state fails to load
  AND `reconcile_kill_target` refuses the cgroup) is orphaned without a kill,
  by the identity-check invariant (invariants.md §Sandboxing, the
  `reconcile_at_startup` bullet). It can still re-lock a directory and block
  the first start, as can a killed task's chmod already in flight.
- An entry the daemon's user cannot chmod (created as root, say) is
  operator-made, not a defect.
