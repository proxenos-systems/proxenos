section: Changed

- **Container and Firecracker sandboxes no longer swap.** A sandbox's memory
  limit now caps its whole memory, and none of it is written to host swap:
  a workload that used to spill into swap is stopped at its limit
  (`MemoryLimitExceeded`) instead.
