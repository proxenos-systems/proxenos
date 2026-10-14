section: Fixed

- **Firecracker and macOS VM sandboxes now apply a recipe's `pids_max` and
  always cap their commands' memory, and the seeded `pids_max` is 4,096.** A
  runaway is stopped before the guest freezes (on macOS a guest-root process
  can lift both). Windows VMs don't yet; saved recipes keep their value.
