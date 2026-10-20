section: Fixed

- **A sync `sandbox exec` or `recipe launch` setup command now stops when
  its client goes away.** Its session closes within seconds, grants
  revoked. A request sent mid-exec, or a client half-closing its write
  side, ends it too; a proxd restart stops the command at once.
