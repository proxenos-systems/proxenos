section: Security

- **A sandbox on a Linux host can no longer create namespaces through
  `clone(2)`.** The container and Firecracker seccomp filters now refuse
  `clone` with any `CLONE_NEW*` flag with `EPERM`, as they already did
  `unshare`; fork and threads are unchanged. macOS and Windows guests run
  no in-guest seccomp and are unchanged.
