section: Security

- **On Windows, mesh SSH connects only to the Windows service named `sshd`.** If another program
  holds the seat's SSH port, the dial is refused with `target_service_unverified`. A seat that
  runs a different SSH server can no longer be reached this way.
