section: Changed

- **A sandbox-wide signal now reaches every process in the sandbox.**
  That includes attach sessions and `setsid`'d processes, so a HUP, USR1 or
  USR2 ends any of them that has no handler for it.
