section: Fixed

- **Closing a session now revokes its capabilities even when one of their
  stored rows is damaged.** Before, one row proxd could not read left all of
  that session's capabilities live.
