section: Security

- **On Windows, mesh SSH connects only to the Windows service named `sshd`.** If another program
  holds the seat's SSH port, the dial is refused with `target_service_unverified`. A seat that
  runs a different SSH server can no longer be reached this way. A proxd that runs without a
  signed-in user, such as a background task, cannot ask Windows about that service and refuses
  every mesh SSH connection.
