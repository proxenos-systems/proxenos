section: Fixed

- **Destroying a Firecracker sandbox can no longer signal a recycled PID.**
  `destroy` now sends its SIGKILL through a pidfd opened at spawn, and
  watches that pidfd to confirm the VMM died.
