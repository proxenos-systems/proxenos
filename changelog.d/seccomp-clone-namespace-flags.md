section: Security

- **A Linux sandbox can no longer create namespaces through `clone(2)`.**
  Both seccomp filters (container and Firecracker tiers) now refuse `clone`
  with any `CLONE_NEW*` flag with `EPERM`, as they already did `unshare`;
  fork and threads are unchanged. Tools that nest namespaces (bubblewrap,
  Chromium's sandbox) fail inside a sandbox.
