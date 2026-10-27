section: Fixed

- **On Windows, `proxenos-ssh dial` no longer outlives a dead ssh.exe.** It
  exits when its input closes. The reported hang, where ssh.exe itself never
  exits, is not fixed yet; a piped Windows `dial` now loses replies sent after
  its input ends.
