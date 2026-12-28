section: Security

- **A grant you revoked stays revoked after a restart.** proxd keeps the newest
  grant set it installed, and a restart no longer goes back to an older file at
  `[grants] set_path`. Removing files does not end grants: a seat can take the set
  again from its own copy or from another machine of the mesh. To end them all,
  sign a new grant set without any.
