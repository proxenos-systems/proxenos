section: Fixed

- **On Windows, proxd's pipe no longer frees its name for a moment after a
  failed client connect or a cancelled accept.** Another local account could
  have created the name then; a client that connected as an accept was
  cancelled is no longer dropped.
