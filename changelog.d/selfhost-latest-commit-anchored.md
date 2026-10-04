section: Fixed

- **`selfhost update --from latest` no longer trusts GitHub's stale run
  listing.** It now takes the newest main commit with a green
  `proxd-artifact-<os>` push build, and a `diverged` running build installs
  with a warning. An older installed updater keeps its old resolver: for the
  first update, run `tools/selfhost/selfhost update --from latest` from a
  checkout containing this fix.
  ([#490](https://github.com/proxenos-systems/proxenos/pull/490))
