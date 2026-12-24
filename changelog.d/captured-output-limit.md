section: Fixed

- **A sandbox command that prints a lot no longer costs the caller its answer.**
  proxd keeps the end of the output, up to one frame (just under 16 MiB; 48 KiB for
  a recipe's setup command), and the report says how many bytes are missing.
