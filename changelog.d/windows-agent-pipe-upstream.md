section: Changed

- **On Windows, `ssh_agent_socket` takes a named pipe.** Set it to
  `\\.\pipe\openssh-ssh-agent`; any other configured shape now refuses
  startup, and an inherited non-pipe `SSH_AUTH_SOCK` (Git Bash's) is
  ignored instead of refusing it.
