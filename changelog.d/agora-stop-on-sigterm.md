section: Fixed

- **Agora now stops in order on SIGTERM, as it does on an interrupt.** On Unix, a
  stop signal sent while it is still starting is held until its run loop takes
  it. When the relay ends on its own, agora exits with an error and does not
  shut the relay down again.
