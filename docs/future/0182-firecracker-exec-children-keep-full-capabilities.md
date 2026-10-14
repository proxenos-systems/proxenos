# future/0182 — Firecracker exec children keep every capability

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** Nothing: resolved in release-readiness T7b (track linux-parity,
> T7). The Firecracker guest's PID 1 now drops every capability, the bounding
> and ambient sets included, before it serves, so an exec holds none, as on the
> container tier, and ADR 0023 §5's claim holds for capabilities. As filed, the
> drop was `Transport::Uds`-gated and every FC exec inherited guest root's
> full set; #459's `DENIED_TTY_IOCTLS` rule stays as defense in depth.
> **Trigger:** the next in-guest change that a capability would make
> reachable (a new allow-listed syscall, an ioctl, a device), a second
> process identity in the guest, or an ADR 0023 revision.
> **Related:** [ADR 0023](../decisions/0023-linux-microvm-firecracker-backend.md)
> §5 (as-built note), `crates/proxenos-agent-entrypoint/src/linux.rs`
> (`drop_all_capabilities`, `start_relays`, `run_tty_exec`),
> `crates/proxenos-agent-entrypoint/src/seccomp_filter.rs`
> (`DENIED_TTY_IOCTLS`), `.claude/hermes-daily/review-459-linux-findings.md`
> (lens 2, LOW-1).
> **Resolved:** release-readiness/T7b (2026-10-13) — the Firecracker guest's PID 1 drops every
> capability, the bounding and ambient sets included, before it serves an exec. See the close
> at the end.

## What the fix looks like

- After the pre-MAC prelude (mounts, loopback, the run dir), PID 1 drops
  every capability from its bounding, permitted, effective and inheritable
  sets before it serves an exec, as the container tier ends up. Or, if PID 1
  needs a capability later, each exec child drops them in `pre_exec`.
- Audit what PID 1 does after arming with capabilities today (the agent
  socket bind in `/run/proxenos`, the SSH client files) and confirm none
  needs one: the files are its own, on its own tmpfs.
- Then the `DENIED_TTY_IOCTLS` rule becomes defense in depth, as the
  container tier's capability checks already are, and ADR 0023 §5's claim
  holds.

## Close (release-readiness T7b, 2026-10-13)

Shipped the first option. `start_relays` brings `lo` up, then drops: on the
container transport when a relay is wired (as before), and on the Firecracker
guest always, gated on `seccomp_allowlist_requested()` (the FC signal, never
an env var). The FC drop empties the ambient and bounding sets first
(`PR_CAP_AMBIENT_CLEAR_ALL`, `PR_CAPBSET_DROP` up to the kernel's last cap,
while CAP_SETPCAP is still held), then the thread's sets (`capset`), single-
threaded under the existing thread-count guard. Emptying the bounding set is
load-bearing: a uid-0 exec gets permitted = bounding back, so clearing the
thread's sets alone would hand every exec the full set again. AVF and HCS are
unchanged (future/0011).

The audit of what PID 1 does after the drop holds: the relay ports are
unprivileged, the agent socket and the run-dir files are uid-0-owned paths on
its own tmpfs, and the 9p shares present the daemon's files as uid 0. The FC
live tier ran 7/7 with this guest (writable bind, share semantics, egress,
the refusal notice, the OOM arm).

Deviation: none. Pinned by the FC live arm reading CapInh/CapPrm/CapEff/
CapBnd/CapAmb as zero for PID 1 and an exec; proved to discriminate on odin
by splicing the gate back to Uds-only (PID 1 and the exec at
000001ffffffffff). `DENIED_TTY_IOCTLS` stays as defense in depth, and ADR
0023 §5's "exactly as the container tier does" now holds for capabilities.
