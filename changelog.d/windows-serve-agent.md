section: Changed

- **On Windows, `[mesh] serve_agent = true` now serves `proxenos/agent/1`
  instead of refusing startup.** Name the agent with a top-level
  `ssh_agent_socket = '\\.\pipe\openssh-ssh-agent'`; a peer is still refused
  unless a signed grant names it.
