section: Fixed

- **Linux: proxd creates the YubiKey factors directory.** On a fresh seat
  proxd makes `<state_dir>/approval/factors`, owner-only, when it starts, so
  the runbook's `mkdir` step is needed only where the directory is missing. `enroll`
  still refuses a directory that group or others can write to.
