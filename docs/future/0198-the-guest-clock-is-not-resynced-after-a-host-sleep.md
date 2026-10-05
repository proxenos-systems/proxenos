# future/0198 — a VM guest's clock falls behind across a host sleep and is never resynced

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. Nothing in the guest corrects its clock after the host sleeps, so it
> stays behind for the sandbox's life. Measured once at 285 s. It skews every guest timestamp (logs,
> build times, file mtimes compared with the host's) and would break anything time-checked in the
> guest: TLS validity at the margin, signed tokens with short lifetimes, `make`-style staleness.
> **Trigger:** a guest tool that fails on clock skew, or the next change to `host_resumed` handling.
> **Related:** `docs/prds/gortyn/results/hermes-daily.md` §S4 event 4;
> [future/0154](0154-host-resume-detector-is-likely-blind-on-windows.md) (host-side resume detection).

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

## Options, none chosen

1. **Resync on `host_resumed`:** a control frame carrying the host's wall clock, which the entrypoint
   applies. A new `SandboxControlFrame` body tag (append-only).
2. **Resync per exec:** the exec request carries the host time and the entrypoint corrects drift past
   a threshold. No new frame, but only corrects when something execs.
3. **A guest time source:** an NTP client needs egress, which the policy model doesn't offer the
   guest itself; a paravirtual clock (virtio RTC, where the platform has one) avoids that.

Check whether the same holds on Firecracker (kvm-clock) before scoping this to AVF.
