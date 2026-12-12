section: Fixed

- **`proxenos-test-client sandbox attach` keeps reading the program's output
  while it sends input**, so the client no longer stalls itself when a program
  echoes its input back. `--raw` can still stall, in the daemon: at the final
  head on AVF it passed 16, 64 and 256 KiB 3 of 3 each and 1 MiB 2 of 3, the
  third stopping after 259,676 bytes. That stop is inferred, not traced, to be
  the daemon's: the daemon logged the same WARN as at the plain-mode stalls.
  Without `--raw`, the same echo still stalls at 1 MiB, 0 of 3, in the daemon.
  Both: owed/release-readiness/t13/151.
