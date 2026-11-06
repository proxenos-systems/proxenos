section: Fixed

- **Destroying a Firecracker sandbox can no longer signal a recycled PID.**
  `destroy` sends its SIGKILL through a pidfd opened at spawn and watches that
  pidfd to confirm the VMM died. A host that lacks pidfd support (Linux 5.10+)
  no longer offers the micro-VM tier: the startup line names the reason.
