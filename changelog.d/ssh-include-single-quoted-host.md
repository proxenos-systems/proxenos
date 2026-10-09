section: Security

- **The include `proxenos-ssh enable` writes now quotes `%h` so that a
  `HostName` line holding `"` (OpenSSH 8.5–9.8) or splitting the hook's
  arguments (Windows) can no longer break out.** OpenSSH 9.6 and later, and
  distributions' patched older builds, refuse such names on the command
  line. `dial` warns while an old include is on disk and names the command
  to re-run: `proxenos-ssh enable` with the include's flags,
  `--identity-agent` for a live door line on Unix, and `--force` where it
  can tell one is needed. Both hooks now refuse (exit 255) any host argument
  that is not a plain hostname (whitespace included; it is no longer
  trimmed), under any Match.
