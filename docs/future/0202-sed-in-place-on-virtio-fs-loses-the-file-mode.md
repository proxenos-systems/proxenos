# future/0202 — a file rewritten by `sed -i` on the AVF guest's virtio-fs mounts comes back mode 0600

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking. An executable script edited in place with `sed -i` on `/harness` or
> `/workspace` loses its exec bit and its group and other bits, so the next run fails `Permission
> denied` with nothing pointing at the edit. Agents edit scripts with `sed -i` routinely. Seen once;
> the cause is not established.
> **Trigger:** the next agent run that fails `Permission denied` on a script it just edited, or the
> next change to the AVF share plane.
> **Related:** [future/0151](0151-the-avf-guest-has-no-writable-tmpfs-for-sockets.md) (the other
> virtio-fs surprise); `harness-recipes.md` §Hermes "Daily use" (the trap, documented);
> `docs/prds/gortyn/results/hermes-daily.md` §S2 "Guest facts".

## What was observed

hermes-daily S2, 2026-10-02, AVF on mac-dev (0.28.2), guest exec as uid 0. The toolchain driver
rewrote `/harness/bin/zigcc` (mode 0755) with `sed -i`. Afterwards, seen from the host
(`hermes-daily-s2-toolchain.txt`, "first wire attempt"):

```
.rwxr-xr-x 82 zigar   (printf > into the existing file: mode kept)
.rw------- 414 zigcc  (sed -i replacement file: mode lost)
```

Every link then failed with ``could not exec the linker `/harness/bin/zigcc` … Permission denied``.
A file rewritten in place with `>` kept its mode. The driver now writes a new file, runs `chmod 755`,
`mv`s it into place and asserts `-x` (`tools/hermes-daily/s2.sh`, stage `wire`). The stage logs of
the failing attempt were overwritten by its rerun; the mode listing above was read at the time.

## What is known

- GNU `sed -i` writes its output to a new temporary file, which `mkstemp` creates at 0600, then
  restores the original's mode and owner on that file before renaming it over the original. A
  replacement that stays 0600 means the restore did not take.
- The same session saw a related virtio-fs mode effect: guest root can't open a mode-0333 file for
  writing on virtio-fs (a third-party test, §S3), which root could on a local filesystem.
- Not yet checked: whether `fchmod` on an open fd returns success without effect on these mounts, or
  fails and `sed` ignores it; and whether the Linux tiers' shares (9p on Firecracker, bind mounts in
  containers) behave the same.

## Next steps

1. Reproduce in the guest: `cp` a 0755 file, `sed -i` it, `stat` it; then the same with a small
   program that `fchmod`s an fd and reports the result.
2. If `fchmod` on an fd is the cause, trace it to the AVF virtio-fs implementation and decide between
   a platform report and documenting it.
