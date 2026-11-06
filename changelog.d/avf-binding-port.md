section: Fixed

- **macOS sandboxes no longer leak descriptors and a thread per lifecycle.** Each AVF sandbox left
  three descriptors and one thread in proxd until a restart, which could exhaust a busy seat. proxd now
  reaches Virtualization.framework through its own crate, `proxenos-avf`.
