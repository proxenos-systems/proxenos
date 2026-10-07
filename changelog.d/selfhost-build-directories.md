section: Changed

- **selfhost installs each build in its own directory, `bin/builds/<sha>/`,**
  with the Touch ID helper (macOS) or the Firecracker VMM (Linux) beside its
  `proxd`. Older flat installs still roll back and prune.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
