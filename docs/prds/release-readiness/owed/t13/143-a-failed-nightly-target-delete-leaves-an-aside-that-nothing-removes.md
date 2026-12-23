# owed/release-readiness/t13/143 — A failed nightly target/ delete leaves an aside that nothing removes

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-09 — the runner-cache-tidy lane (ci/nightly-runner-cache-wipe); number assigned by the orchestrator

## The gap

`nightly-cache-refresh.yml`'s `refresh-windows` and `refresh-macos` rename `target/` to
`target.wipe-<run id>-<attempt>` and then delete that path. If the delete fails or the job is
cancelled or times out during it, the aside stays. Nothing removes it later: the lanes' Reset tree
step (`git clean -ffd`, without `-x`) keeps ignored paths inside an untracked folder, and
`.gitignore`'s bare `debug` matches the aside's `debug/`, which holds most of the build. A scratch
repository with git 2.54 on macOS kept `debug/` and removed the rest; this was not measured on
either runner. The next night's aside takes a new name, so repeated failed deletes pile up.

## Bounds

- The run that leaves an aside is red, and its log names the aside's path.
- Each runner's bootstrap disk floor still fails its lane before the disk fills.
- The caches were cleared on the evening of 2026-12-08, so a first-night aside holds about one
  day's growth.

## Candidate fix

- A step that removes earlier asides by exact name, each checked as the wipe checks `target/`,
  never by a glob.
- Or an operator runbook line: remove `target.wipe-*` by hand when a nightly wipe is red.
- Shipped in PR #928, in both wipe steps (`refresh-windows`, `refresh-macos`): the next night's
  run deletes an earlier aside by its exact name after `target/`'s checks. This item closes when
  an in-tree pin drives a wipe step.
