section: Changed

- **On Windows, `[mesh].ssh_host_keys_dir` absent now means
  `C:\ProgramData\ssh`, and the exposure scanner checks Windows seats.** The
  loopback-sshd runbook gains a Windows section with a dead-man script; the
  Windows known_hosts defaults have no reader yet.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
