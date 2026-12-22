section: Fixed

- **On Windows, a sandbox VM is reported stopped only when Windows confirms it.** A stop that
  cannot be confirmed leaves the sandbox active; destroy it again to retry.
