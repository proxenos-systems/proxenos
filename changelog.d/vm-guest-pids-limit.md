section: Fixed

- **A recipe's `pids_max` now applies inside Firecracker and macOS VM
  sandboxes, with a memory ceiling, and the seeded default is 4,096.** A
  runaway process tree stops at the limit and is OOM-killed before the guest
  freezes. Windows VMs don't apply it yet; recipes saved earlier keep their value.
