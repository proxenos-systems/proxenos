section: Added

- **`proxenos-test-client sandbox attach --raw` runs a program with the guest
  terminal set raw before any input is sent,** so a program on the other end
  can use attach as a byte pipe (measured on macOS (AVF) only: both ways at
  once passed at 16 and 64 KiB, at 256 KiB in most runs but not all, and never
  at 1 MiB; owed/release-readiness/t13/147). The output filter is off and
  the exit record goes to stderr; the guest needs `sh` and `stty`.
