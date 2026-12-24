section: Security

- **A mesh connection now has a limit on unread data, 32 MiB.** Before, it had none for the
  connection as a whole. The first message on an SSH stream may be at most 4 KiB.
  The sandboxes on one seat now hold at most 16 SSH connections to one other seat
  together. About 24 SSH connections to one seat whose output nobody reads, such as
  suspended ones, hold up all other SSH to it until some are read or closed.
