section: Changed

- **Container and Firecracker sandboxes no longer swap.** A sandbox's memory
  limit now caps its whole memory: a workload that spilled into swap is
  stopped at its limit instead. On a host without per-cgroup swap accounting,
  limits cap RAM only, and proxd warns at startup.
