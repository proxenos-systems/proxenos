section: Fixed

- **`proxenos-test-client sandbox attach` keeps reading the program's output
  while it sends input.** With `--raw`, a program echoing its input back did
  not stall in any live run, up to 4 MiB (four runs; the counts:
  owed/release-readiness/t13/151, Bounds). Without `--raw`, the same echo
  still stalls at 1 MiB, in the daemon (owed/release-readiness/t13/151).
