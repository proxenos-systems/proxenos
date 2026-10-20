section: Fixed

- **A sandbox exec's wall time is now enforced.** Past it, the daemon stops
  that exec alone and reports `wall_clock_exceeded`; the test-client's 30 s
  default now applies (`--wall-time-ms 0` or `--exec-wall-ms 0` disables it).
