section: Fixed

- **A macOS sandbox whose creation fails at its audit record no longer keeps
  running.** If writing the `sandbox.created` audit row failed after the VM had
  started, the create returned an error but left the VM running with its
  network policy in place, unlisted to the caller. The VM is now stopped, its
  network policy released and its pending handshake withdrawn; if the stop
  cannot be confirmed, the error says the sandbox may still be running.
