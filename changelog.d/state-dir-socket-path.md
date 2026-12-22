section: Fixed

- **A Linux state directory too long for a sandbox's sockets is refused up front,
  with the fix.** Creates failed with a raw internal error; proxd's startup log now
  names the problem too.
