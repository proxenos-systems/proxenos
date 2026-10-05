section: Fixed

- **`selfhost update --from branch:<name>` now resolves from the branch's
  commits, not GitHub's stale run listing.** It checks every artifact page,
  skips expired bundles and warns when HEAD was never dispatched. For a deleted
  or rebased branch, use `--from run:<id>`.
  ([#493](https://github.com/proxenos-systems/proxenos/pull/493))
