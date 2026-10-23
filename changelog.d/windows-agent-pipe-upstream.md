section: Changed

- **On Windows, `ssh_agent_socket` takes a named pipe.** Set it to
  `\\.\pipe\openssh-ssh-agent`; any other configured shape now refuses
  startup, and an inherited non-pipe `SSH_AUTH_SOCK` (Git Bash's) is
  ignored instead of refusing it. A configured pipe name Windows would
  rewrite before opening it (a `/`, or a trailing dot or space) refuses
  startup too, since it can reach a pipe on another machine; and an agent
  pipe whose open stalls answers as unavailable after about two seconds
  instead of holding the request, and holds proxd's exit for at most that
  long. An agent pipe that exists but refuses proxd's account (as when
  another account holds its name) is warned once, not only at startup.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
