section: Fixed

- **`proxd join` on Windows no longer stops part-way with "Access is denied"
  when antivirus scans the install record it just wrote.** If a join stopped
  this way, run `proxd leave`, then join again.
