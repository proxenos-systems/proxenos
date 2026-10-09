section: Security

- **`proxenos-ssh enable` closes a `HostName` breakout in the generated ssh
  include.** On OpenSSH 8.5–9.8 a `HostName` holding `"` could run a shell
  command through the old include's `"%h"`; on Windows it could append a
  proxenos-ssh flag such as `--pipe=`. Unix now single-quotes `%h`, both
  platforms put `--` before it, and both hooks refuse a host that is not a
  plain hostname. Re-run `proxenos-ssh enable` with the same flags to
  upgrade an existing include.
