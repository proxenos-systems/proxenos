section: Security

- **A rootless Linux sandbox's rootfs is now a read-only mount.** A sandbox can
  no longer chmod, chown, retime or set xattrs on the shared base image; writes
  there fail `EROFS`. On Linux this release replaces the base image at its
  first start, which discards any change a sandbox made to it earlier; the
  wipe first restores owner access to any directory a sandbox locked.
