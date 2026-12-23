section: Fixed

- **On Windows, proxd no longer refuses to start when `state.db-wal` or `state.db-shm` goes away
  while it checks the state folder.** This could happen once when it started just as another
  process closed the same store; the next start worked.
