section: Fixed

- **Firecracker and macOS VM sandboxes now apply a recipe's `pids_max` and
  always cap their commands' memory, and the seeded `pids_max` is 4,096.** A
  runaway process tree is stopped or OOM-killed before the guest freezes.
  Windows VMs don't yet; recipes saved earlier keep their value.
