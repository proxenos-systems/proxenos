section: Fixed

- **A container sandbox past its wall-clock limit is only recorded as stopped
  once proxd sees it die.** A stop that cannot be confirmed keeps the sandbox
  listed and destroyable, logs a warning, and is retried.
