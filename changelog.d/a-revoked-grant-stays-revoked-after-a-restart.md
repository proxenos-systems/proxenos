section: Security

- **A grant you revoked stays revoked after a restart.** proxd keeps the newest
  grant set it installed, and a restart no longer goes back to an older file at
  `[grants] set_path`. Removing that file alone no longer leaves a seat without
  grants: stop proxd and remove `mesh/grant-set.kept.bin` too.
