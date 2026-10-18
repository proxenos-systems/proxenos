section: Security

- **A rootless Linux sandbox's rootfs is now a read-only mount.** A sandbox can
  no longer chmod, chown, retime or set xattrs on the shared base image; writes
  there fail `EROFS`. On Linux this release replaces the base image at its
  first start, which discards earlier changes; but if a sandbox removed a
  directory's owner read permission there (or owner write or search from a
  non-empty one), proxd fails to start with `wipe …/base-image: Permission
  denied`. Remedy: stop proxd, `chmod -R u+rwX` then delete
  `<state_dir>/base-image`, start proxd.
