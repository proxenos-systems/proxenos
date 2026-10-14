section: Added

- **On Windows, `ssh_agent_forward_seat` opens the host agent door, and
  `proxenos-ssh enable --identity-agent` points OpenSSH at it.** The door is
  the pipe `\\.\pipe\proxenos-agent`; `enable` writes it as
  `IdentityAgent "//./pipe/proxenos-agent"`.
