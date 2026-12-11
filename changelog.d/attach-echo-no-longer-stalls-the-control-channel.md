section: Fixed

- **An attach whose program echoes a large input back no longer stalls.**
  The daemon's per-sandbox control channel and its attach relay each read
  while they send, so 4 MiB echoes now complete on the AVF, Firecracker and
  Linux container tiers.
