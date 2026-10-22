section: Fixed

- **A failed wall-clock stop no longer retires a live macOS or Windows
  sandbox.** When a sandbox's time limit expired and the VM's stop did not
  confirm, the daemon still marked the sandbox terminated and dropped its
  tracking, so the VM could keep running with no way to destroy it. The
  sandbox now stays listed as active, the daemon logs a warning and retries
  the stop (10 s, doubling to every 5 minutes) until it is confirmed or you
  destroy the sandbox, as native Linux already did.
