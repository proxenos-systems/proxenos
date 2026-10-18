section: Fixed

- **Firecracker and Windows guests built on an SELinux host no longer differ
  from build to build because of the SELinux label.** `mkfs.ext4` no longer
  copies the build container's per-run label into every inode. Hosted-CI
  Firecracker guests never carried it.
