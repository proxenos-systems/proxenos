section: Changed

- **The daemon locks its state directory before it reads anything.** The lock
  is a small file beside the state directory, so the account must be able to
  create files in its parent. Stop an older daemon before running a newer one,
  `proxd join` or `proxd leave`: it does not take this lock.
