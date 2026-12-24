section: Changed

- **A closed SSH stream's audited `duration_ms` and a closed agent connection's
  `duration_us` now count the time the host slept, on every platform.** Rows
  written by 0.31.1 or earlier leave it out on Linux and macOS.
