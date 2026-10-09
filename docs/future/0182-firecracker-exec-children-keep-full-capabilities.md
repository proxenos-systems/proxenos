# future/0182 — Firecracker exec children keep every capability

> **Status:** Open
> **Kind:** hardening
> **Blocking:** **Track linux-parity (T7)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Was recorded as
> not blocking: the VM is this tier's isolation boundary, and nothing an exec
> does with guest root crosses it. But ADR 0023 §5 says the guest runs the
> in-guest MAC stack "exactly as the container tier does", and for capabilities
> it does not. A container exec has no capabilities: youki sets an empty set,
> and `drop_all_capabilities` drops `CAP_NET_ADMIN` after a relay-wired init's
> loopback bring-up. That drop is `Transport::Uds`-gated (`start_relays`), so on
> Firecracker the entrypoint is guest root with the full set, and every exec it
> spawns inherits it. #459's review (lens 2) showed what that allows once ptys
> exist: one guest process injected input into another's terminal (`TIOCSTI`)
> and took over PID 1's console (`TIOCCONS`). #459 closed those two (and
> `TIOCLINUX`) with an argument rule in the in-guest seccomp filter
> (`DENIED_TTY_IOCTLS`); the capability gap itself is open. Seccomp, landlock
> and `no_new_privs` still apply, and `mount`, `mknod`, `ptrace` and the module
> calls stay outside the allow-list.
> **Trigger:** the next in-guest change that a capability would make
> reachable (a new allow-listed syscall, an ioctl, a device), a second
> process identity in the guest, or an ADR 0023 revision.
> **Related:** [ADR 0023](../decisions/0023-linux-microvm-firecracker-backend.md)
> §5 (as-built note), `crates/proxenos-agent-entrypoint/src/linux.rs`
> (`drop_all_capabilities`, `start_relays`, `run_tty_exec`),
> `crates/proxenos-agent-entrypoint/src/seccomp_filter.rs`
> (`DENIED_TTY_IOCTLS`), `.claude/hermes-daily/review-459-linux-findings.md`
> (lens 2, LOW-1).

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
