section: Fixed

- **selfhost no longer rolls back a healthy update whose daemon is still
  verifying its audit chain.** `install`, `update` and `rollback` wait up to
  120 s, report progress every 5 s, and on a timeout show proxd's own log.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
