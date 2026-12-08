section: Fixed

- **A Firecracker sandbox whose creation fails at its audit record can no
  longer finish its handshake.** If the VM's stop could not be confirmed, its
  pending handshake stayed armed, so it could still be sent its credentials.
  The handshake is now withdrawn before the stop, and the error says the
  sandbox may still be running.
