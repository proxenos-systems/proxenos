# owed/release-readiness/t13/42 — A rolled-back create leaves an orphan terminal event

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** after 1.0: When the `sandbox.created` append fails and the rollback's stop is
> unconfirmed or finds the VM already stopped, the audit log later carries a terminal event for a
> sandbox with no `sandbox.created`, which an auditor cannot explain from the log. It needs an
> audit-store fault; no state leaks (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-01 — #796's fifth delta (run 41390636265, finding 5), ruled a found defect by rr-avf-port-s2-14 (5); number assigned by proxenos-cf (21:05 PST, rr-process-5)

## The gap

On the macOS AVF tier, `create()` inserts the sandbox's store row, starts the VM, registers its
`ActiveVm` entry and supervisor, and only then appends `sandbox.created`. When that append fails,
`roll_back_failed_append` (`crates/proxenos-sandbox/src/backend/native_macos_vm.rs`) unregisters egress,
forfeits the pending handshake and runs the gated close. The function itself appends no terminal event —
the store just refused one, and there is no `sandbox.created` to close. But on two arms the entry and
its supervisor stay, and the supervisor later closes the row through its own observation and appends
`sandbox.unexpected_termination`:

- **an unconfirmed stop** (the close's stop failed or timed out; since 0118's retry on this tier), and
- **a stop that found the VM already stopped** (`Closed::ObservedStopped`, the Firecracker peek rule, since
  `6b68a9a7`).

So the audit log carries a terminal event for a sandbox that has a row but no `sandbox.created`: an
orphan an auditor reconciling events against creates cannot explain from the log alone. The requestor
rule holds (the owner is `actor_user` on the event); what is missing is the create that never got recorded.

## Bounds

- It needs the `sandbox.created` append to fail after the row insert succeeded — the audit store refusing
  one write while the sandbox store accepted another (the T7a twins' shape), rare by construction.
- The row's reason is right; no state leaks; `destroy()` on the sandbox behaves as for any other.
- The `Claimed` arm (the close confirmed the stop) appends nothing and closes the row `Killed { 9 }`: no
  orphan there.

Note (2026-12-27, ADR 0039): the Linux container is gone, and with it the ordering that the second
candidate names as its example. The gap on macOS is as described.

## Candidate fixes (unverified)

- Mark the entry (or the row) as "created-audit failed" in the rollback, so the supervisor's close
  records the row but skips the terminal event, or appends it with a reason that names the failed
  create — a design choice: an audit shape is normative (CLAUDE.md §Audit & identity).
- Append `sandbox.created` BEFORE the entry is registered (the ordering the container tier has), so a
  failed append never leaves a supervisor behind; costs the create's rollback ordering pins
  (`the_create_rollback_forfeits_the_handshake_before_its_stop` and siblings).
