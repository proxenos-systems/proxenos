# future/0300 — A per-build install directory with one atomic switch for the Linux app's daemon set

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not a release gate. The Linux app installs proxd and its
> helpers file by file into `<state_dir>/bin`, so a refresh needs per-file
> move-aside, a whole-set rollback and a never-start-on-incomplete rule to
> avoid running a mixed set (an old proxd beside a new helper, or the
> reverse). What remains open — the recorded residual of the gortyn/phase-7
> code security review (#665): a double fault (a rename fails mid-install AND
> a rename-back fails) or a single fault that kills the install mid-rename
> (the app killed, a power loss) leaves a stopped but enabled unit that a
> later login, the toggle or Restart can start on a mixed set; and a refresh
> stops only the unit, so a daemon run by hand from the stable path keeps
> running beside the new siblings; and the lock serializing refresh, the
> toggle and Restart is in-process, with no single-instance guard, so a
> second app instance can refresh concurrently.
> **Trigger:** (1) the next bug found in the app's install / refresh /
> rollback machinery (`app/src-tauri/src/systemd.rs`); (2) the Linux
> packaging work (an updater, a `.deb`/AppImage install-path change, or a
> second installed component).
> **Related:** `docs/prds/gortyn/phase-7-code-security-review.md` (S8, §The
> fix PR's review round, §Residuals); `docs/architecture/linux-packaging.md`
> (the launch-at-login and refresh passages); the operator rulings of
> 2026-10-15 (enable() installs only on a first install; the cut of the
> install-incomplete marker layer).

## The idea

Install each build into its own directory, `<state_dir>/bin/<build-id>/`
(proxd and every sibling together, staged whole), then switch ONE pointer
atomically: a `current` symlink renamed over the old one, or the unit's
`ExecStart` rewritten and reloaded. A failure before the switch leaves the
old build untouched; after it, the new build is whole. Per-file `.prev`
files, the rollback loop, and the mixed-set state disappear by construction;
the old build's directory is the rollback target (switch the pointer back)
and is pruned after a successful start.

## What it must keep

- The operator's rulings: `enable()` installs only on a first install and
  never replaces an installed build; Refresh (strictly newer than the
  connected daemon, re-checked by the command) is the only replacer.
- Stop the running unit before the switch, start it after.
- `runner.rs` resolves helpers beside `current_exe()`; a symlinked `current`
  must resolve to the build directory (canonicalize) so proxd and its
  helpers always come from one build.

## Cost

A layout change in `systemd.rs`, `tools/selfhost/selfhost` (which uses its
own per-stamp directories already — compare), the unit template, and the
packaging docs; a one-time migration of an existing flat `<state_dir>/bin`.
