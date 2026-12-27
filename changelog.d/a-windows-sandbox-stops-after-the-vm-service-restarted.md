section: Fixed

- **A Windows sandbox can be stopped after Windows' VM service restarted.** Every stop failed
  until then, and after a restart of the helper the sandbox was reported stopped while it ran
  on. Install the helper again to get the fix.
