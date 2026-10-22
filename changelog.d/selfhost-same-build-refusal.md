section: Fixed

- **`selfhost update` and `install` no longer overwrite the running or rollback build.**
  A candidate with the same build stamp as `current` or `lkg` (an uncommitted tree stamps
  `<sha>-dirty` every time) is refused before any file changes: commit, or install another
  build first.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
