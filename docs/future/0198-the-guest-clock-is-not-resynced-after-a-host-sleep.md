# future/0198 — a VM guest's clock falls behind across a host sleep and is never resynced

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. Nothing in the guest corrects its clock after the host sleeps, so it
> stays behind for the sandbox's life. Measured once at 285 s. It skews every timestamp the guest
> takes from its own clock (logs, build times) and every guest comparison of that clock with a file's
> mtime, which on the shared mounts the host stamps; it would break anything time-checked in the
> guest: TLS validity at the margin, signed tokens with short lifetimes, `make`-style staleness.
> **Trigger:** a guest tool that fails on clock skew, or the next change to `host_resumed` handling.
> **Related:** `docs/prds/gortyn/results/hermes-daily.md` §S4 event 4;
> [future/0154](0154-host-resume-detector-is-likely-blind-on-windows.md) (host-side resume detection);
> [future/0202](0202-sed-in-place-on-virtio-fs-loses-the-file-mode.md) (the other virtio-fs metadata
> surprise: file modes).

## What was observed

hermes-daily S4, 2026-10-04, AVF on mac-dev (0.28.2): the lid closed during an unattended run, for
three sleeps of 36, 77 and 169 s (`pmset -g log`). The run continued; afterwards the guest clock was
about 285 s behind the host and stayed there, so that run's stage times are on the slow clock. The
three sleeps total 282 s, so the guest lost what the host slept. Excerpts (`pmset`, proxd's
`host_resumed` lines, the guest-versus-host stage times): `hermes-daily-s5-evidence.txt`.

## Why

- Nothing sets the guest clock after boot: no NTP client in the AVF guest image, no `clock_settime`
  in `proxenos-agent-entrypoint` (`settimeofday` appears only in its seccomp allow-list,
  `crates/proxenos-agent-entrypoint/src/lib.rs:99`), and no time field in `SandboxControlFrame`
  (`proto/sandbox_control.proto`).
- proxd detects the wake (`host_resumed`, `crates/proxenos-daemon/src/host_clock.rs:69-101`) but only
  logs it and records it for the mesh status read; it sends nothing to running VMs.

## 2026-10-04: mtimes on the shared mounts are host-stamped

Measured on mac-dev, AVF, 0.28.2, in a short `hermes-fn` sandbox, as guest root. The guest clock was
set 300 s back (`date -s "@$(( $(date +%s) - 300 ))"`), then four writes went to the virtio-fs
`/workspace` mount: create and write a new file, truncate and rewrite an existing one, `touch` a new
file, `touch` an existing one. Each was then read with `stat -c %Y` in the guest and `stat -f %m` on
the host (Unix seconds):

```
host at launch 1791175883 · guest before skew 1791175883 · guest after date -s 1791175583 (-300 s)

file                         guest stat   host stat
new_write                    1791175884   1791175884
pre_existing (rewritten)     1791175884   1791175884
touched                      1791175884   1791175884
pre_existing_touch_target    1791175885   1791175885
```

Every mtime came from the host's clock, not the writing guest's, for content writes and for `touch`
(`utimensat` to now) alike, and the guest reads back the same host-stamped values. For this item:

- The skew shows in one direction only. To a guest whose clock lags, a file written on a shared
  mount after a sleep looks up to the lag in the future; the host's view of the same files is
  consistent. Exposed are guest tools that compare an mtime with the guest's own clock: build
  staleness (`make`'s "modification time in the future" warning), cache expiry, liveness heartbeats.
- A tool avoids it by comparing mtimes with each other, or with a probe file's mtime written to the
  same filesystem, rather than with its own wall clock. Same filesystem matters: a guest-local file
  takes the guest's clock, so comparing it with a shared one carries the lag. panoptest 0.5.0's
  liveness check now does exactly that (proxenos-systems/panoptest#10).
- It does not resolve the item: everything else the guest timestamps is still on the slow clock.

## Options, none chosen

1. **Resync on `host_resumed`:** a control frame carrying the host's wall clock, which the entrypoint
   applies. A new `SandboxControlFrame` body tag (append-only).
2. **Resync per exec:** the exec request carries the host time and the entrypoint corrects drift past
   a threshold. No new frame, but only corrects when something execs.
3. **A guest time source:** an NTP client needs egress, which the policy model doesn't offer the
   guest itself; a paravirtual clock (virtio RTC, where the platform has one) avoids that.

Check whether the same holds on Firecracker (kvm-clock) before scoping this to AVF.
