section: Fixed

- **On Windows, `proxenos-ssh dial` now exits when ssh.exe closes its
  input.** A dead or stopped ssh.exe no longer leaves the dial holding the
  mesh stream and the target's session open. On Unix, the dial still keeps
  relaying after end of input (OpenSSH ends it by signal).
