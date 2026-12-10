section: Fixed

- **`proxenos-test-client sandbox attach` keeps reading the program's output
  while it sends input,** so a program that echoes its input back no longer
  stalls `--raw` (the live counts: owed/release-readiness/t13/147's close).
  Without `--raw`, the same echo still stalls at 1 MiB, in the daemon
  (owed/release-readiness/t13/151).
