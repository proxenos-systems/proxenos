section: Security

- **A rootless Linux sandbox's rootfs is now a read-only mount.** A sandbox can
  no longer chmod, chown, retime or set xattrs on the base image all sandboxes
  share; writes there now fail `EROFS` instead of `EACCES`.
