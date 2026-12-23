section: Fixed

- **On Windows, proxd no longer refuses to start when one of its database's side files is gone
  by the time it checks it.** This could happen once when it started just as another process
  closed the same store; the next start worked.
