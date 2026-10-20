section: Fixed

- **A sync `sandbox exec` or `recipe launch` setup command now stops when
  its client goes away.** The session closes at once with its grants
  revoked. A request sent mid-exec ends that session too, and a proxd
  restart now stops the command at once instead of letting it finish.
