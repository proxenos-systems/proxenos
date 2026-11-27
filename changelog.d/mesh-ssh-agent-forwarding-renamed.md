section: Changed

- **SSH-agent forwarding between seats moves to `proxenos/ssh-agent/1`, and
  `[mesh].serve_agent` is now `serve_ssh_agent`.** A config that still holds
  `serve_agent` refuses to start. Upgrade every seat in a mesh together: until
  then, seats on different versions cannot forward SSH-agent requests to each
  other.
