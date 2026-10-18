section: Fixed

- **A Firecracker guest's rootdisk and archive, and a Windows guest's raw
  ext4, built on an SELinux host are now the same bytes from build to
  build.** `mkfs.ext4` no longer copies the build container's per-run SELinux
  label into every inode. Hosted-CI Firecracker guests were already stable.
