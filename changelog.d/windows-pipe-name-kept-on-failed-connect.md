section: Fixed

- **On Windows, a failed client connect no longer frees proxd's pipe name for
  a moment.** Another local account could have created the name in that gap;
  the listener now stands the next instance up before it closes the failed
  one.
