section: Security

- **A rootless Linux sandbox's rootfs is now a read-only mount.** A sandbox can
  no longer chmod, chown, retime or set xattrs on the shared base image; writes
  there fail `EROFS`. On Linux this release replaces the base image at its
  first start, which discards any change a sandbox made to it earlier: it
  first kills every surviving sandbox it can identify, then restores owner
  access to any directory a sandbox locked. If that start still fails on the
  wipe, stop any leftover sandbox (`systemctl --user stop 'proxenos-*.scope'`)
  and proxd, find an entry the daemon's user cannot chmod (`find
  <state_dir>/base-image ! -user "$(id -un)"`, such as one created as root),
  fix it by hand, delete `<state_dir>/base-image` and start proxd.
