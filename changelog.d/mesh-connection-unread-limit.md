section: Security

- **A mesh connection now has a limit on unread data, 32 MiB.** Before, it had none for the
  connection as a whole. The first message on an SSH stream may be at most 4 KiB.
