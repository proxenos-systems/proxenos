section: Fixed

- **A sandbox exec's wall time is now enforced.** Past it, the daemon stops
  that exec alone and reports `wall_clock_exceeded` (an `internal` error if the
  exec never started); the test-client's 30 s default now applies (`0` disables).
