section: Fixed

- **On Windows, proxd no longer fails to start when one of its database's side files goes away
  while it checks the state folder.** This could happen once when it started just as another
  process closed the same store; the next start worked.
