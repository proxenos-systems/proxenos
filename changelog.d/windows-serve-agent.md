section: Changed

- **On Windows, `[mesh] serve_agent = true` now serves `proxenos/agent/1`
  instead of refusing startup.** Name the agent with a top-level
  `ssh_agent_socket = '\\.\pipe\openssh-ssh-agent'`; a peer is still refused
  unless a signed grant names it. It refuses from a network logon (an SSH
  session), where the agent signs nothing. proxd now refuses a state
  directory or `state.db` granting anyone but its account and SYSTEM; one it
  creates is set that way, and an existing one is migrated by hand.
