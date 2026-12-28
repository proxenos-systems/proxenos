# owed/release-readiness/t9/185 — proxd's warning about a shared daemon folder says more than can happen on Linux and macOS

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None: a user reads a warning that is too strong; what proxd allows or refuses does not depend on it.
> **Filed:** 2026-12-27 — found while the texts of the Linux container's removal were written (ADR 0039)

## The gap

When a bind covers the daemon's state or runtime directory, proxd warns at create. Two of the log
lines (`warn_on_ssh_hook_binds`, `crates/proxenos-kernel/src/sandbox_create.rs`), the one for a
writable bind and the one for a read-only bind, say that the sandbox then reaches the sockets there:
those of other sandboxes, the daemon's own and the host agent door. That was so in the Linux
container, which is gone. On Firecracker and macOS a guest was measured (2026-12-26) not to reach a
host socket through a shared folder; it gets the files. `docs/architecture/invariants.md` repeats
the lines' words with "the WARN calls it a session-wide grant".

## Bounds

- The warning is right to come: the sandbox can read the daemon's files there, and change them
  through a writable bind.
- `read_only_state_binds_emit_a_socket_warning_without_agent_brokering` asserts the old words of the
  read-only line, and the record of `gortyn/phase-3` cites that test.

## Candidate fix

Let both lines speak of the files only, and change the test's words and the sentence in
`invariants.md` with them. The cited test then needs its own proof again.
