section: Fixed

- **`proxd join` on Windows no longer stops part-way with "Access is denied"
  when antivirus scans the install record it just wrote.** If a join stopped
  this way, `proxd leave` removes nothing but names the join's files: with the
  daemon stopped, delete those by hand, then join again.
