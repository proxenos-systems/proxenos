section: Security

- **A rootless Linux sandbox's rootfs is now a read-only mount.** A sandbox can
  no longer chmod, chown, retime or set xattrs on the shared base image; writes
  there fail `EROFS`. An image changed before this release persists: stop
  proxd, `chmod -R u+rwX` then delete `<state_dir>/base-image`, start proxd.
