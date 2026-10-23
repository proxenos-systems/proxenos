section: Fixed

- **Linux: `proxenos-factor enroll` creates the factors directory.** On a
  fresh seat it makes `approval/factors`, owner-only, under the state
  directory, so the runbook's `mkdir` step is gone. A directory that already
  exists with a wider mode is still refused.
