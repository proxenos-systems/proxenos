section: Fixed

- **A Firecracker or Windows guest built on an SELinux host is now the same
  bytes from build to build.** `mkfs.ext4` no longer copies the build
  container's per-run SELinux label into every inode. CI-built guests were
  already stable.
