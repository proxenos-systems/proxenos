section: Changed

- **A closed tunnel's audited `duration_ms` now counts the time the host slept,
  on every platform.** It runs from the connection attempt to the close by the
  wall clock, so it includes the name lookup. Older rows are unchanged.
