section: Fixed

- **A sync `sandbox exec` or `recipe launch` setup command now stops when
  its client goes away.** Its session closes within seconds, grants
  revoked, not when the command ends. A request sent mid-exec ends that
  session too, and a proxd restart now stops the command at once.
