section: Security

- **The include `proxenos-ssh enable` writes now quotes `%h` so that a
  `HostName` line holding `"` (OpenSSH 8.5–9.8) or splitting the hook's
  arguments (Windows) can no longer break out.** OpenSSH 9.6 and later, and
  distributions' patched older builds, refuse such names on the command
  line. `dial` warns while an old include is on disk;
  re-run `proxenos-ssh enable` with the same flags (a changed install path,
  or an include older than 0.27.0, needs `--force`).
