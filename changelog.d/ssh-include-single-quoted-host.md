section: Security

- **The include `proxenos-ssh enable` writes now quotes `%h` so that a
  `HostName` line holding `"` (OpenSSH 8.5–9.8) or splitting the hook's
  arguments (Windows) can no longer break out.** ssh itself refuses such
  names on the command line. Re-run `proxenos-ssh enable` with the same
  flags; an include older than 0.27.0 needs `--force`.
