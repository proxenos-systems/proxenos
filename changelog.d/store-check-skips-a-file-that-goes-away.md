section: Fixed

- **On Windows, proxd no longer refuses to start when `state.db-wal` or `state.db-shm` is gone
  by the time it checks it.** This could happen when it started just as another process closed
  the same store. A start can still be refused while such a file is being removed; try again
  once the other process has ended.
