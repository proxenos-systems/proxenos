section: Fixed

- **Sandboxes now reap orphaned processes.** On the container, Firecracker
  and macOS tiers the sandbox's init collects processes reparented to it, so
  a killed process group no longer leaves zombies holding PID slots for the
  sandbox's life.
