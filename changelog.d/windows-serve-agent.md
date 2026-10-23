section: Changed

- **On Windows, `[mesh] serve_agent = true` now serves `proxenos/agent/1`
  instead of refusing startup.** Name the agent with a top-level
  `ssh_agent_socket = '\\.\pipe\openssh-ssh-agent'`; a peer is still refused
  unless a signed grant names it. It refuses from a network logon (an SSH
  session), where the agent signs nothing. proxd now refuses a state
  directory granting anyone but its account and SYSTEM, or whose DACL is not
  protected with both entries inherited by files and subfolders at every
  depth, and refuses a `state.db`, its `-wal`, `-shm` or `-journal` file or
  `config.toml` granting anyone else (`config.toml` judged on the handle it
  is read through, before startup uses it); a directory it creates is set
  that way, and an existing one is migrated by hand. It refuses the same of
  the mesh root, snapshot and grant set and the directory holding each (at
  startup by not starting, at a later poll by keeping the installed set,
  with a WARN), and of `ssh\host-pins` (the pin read fails). Copy mesh files
  into place: a move keeps the old DACL. An `ssh\host-pins` an elevated
  proxd wrote is now refused; reset it with
  `icacls <state>\ssh\host-pins /reset`. A configured path whose
  directories are all absent is judged by its first existing ancestor, and
  refuses startup if that grants anyone else (a drive root).
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
