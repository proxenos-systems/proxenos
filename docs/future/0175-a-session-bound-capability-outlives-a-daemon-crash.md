# future/0175 — A session-bound capability outlives a daemon crash, and another session can attenuate it

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking; no gain in v1. Session-bound capabilities are
> revoked in exactly one place, the connection teardown in
> `handle_connection` (`proxenos-kernel/src/dispatch/mod.rs`, step 8,
> `revoke_session_capabilities`). A daemon that crashes or is SIGKILLed
> never runs it, and nothing at startup sweeps the rows of sessions left
> open, so they stay unrevoked forever. They cannot be USED again (a later
> session has a new id, and `check_binding` refuses a session binding that
> is not the caller's), except through a credential handle that has not
> expired: its use is checked under the session that made it
> (owed/release-readiness/t13/183). But `AttenuateCapability` checks only
> that the parent belongs to the calling user and is unrevoked and unexpired
> (`handle_attenuate_capability` in `dispatch/capabilities.rs`, then
> `CapabilityEngineImpl::attenuate`) — never the parent's BINDING. So a
> later session of the same user can turn an orphaned session-bound
> capability into a user-bound child that outlives every session.
> Attenuating needs the owner's `CapabilityIssue`, which is unbounded in v1
> (ADR 0007 D2) and can mint the same child directly, so the path adds no
> authority today.
> **Trigger:** a bounded `CapabilityIssue` (a delegated or attenuated issue
> right, the first non-owner seat), or any consumer that treats "unrevoked"
> as "live" (`cap list --scope user`, the app's Grants pane).
> **Related:** [future/0156](0156-a-direct-capability-revoke-is-unattributed-and-can-land-without-its-row.md)
> (the other revoke-path gap), [future/0176](0176-a-capability-list-past-the-frame-cap-closes-the-connection.md)
> (the rows this leaves behind are part of what that list carries),
> ADR 0007 (scoped minting; `CapabilityIssue` unbounded).

## Found

The PR #459 review (2026-10-01): `sandbox attach` now mints its exec
capability bound to the client's session, on the reasoning that it is
revoked when the client exits. That holds for every client exit, and for a
daemon that shuts down cleanly; it does not hold across a daemon crash. The
attach capability is scoped to one sandbox's name, so an orphaned one is
narrow, but the gap is the engine's, not the attach's.

## The fix it wants

1. **A startup sweep.** At daemon start, before the IPC listener accepts,
   revoke every unrevoked capability bound to a session the identity store
   still shows open, and close those sessions with a reason that says what
   happened (`daemon_restart`), attributed like the teardown path's rows.
   The sandbox reconcile (`reconcile_at_startup`) is the precedent for
   "observe what a crash left and close it".
2. **Attenuate checks the parent's binding.** A session-bound parent may
   only be attenuated by its own session, a task-bound one by its task; a
   child may not outlive its parent's binding (a user-bound child of a
   session-bound parent is the shape to refuse). This is the attenuation
   order (`Attenuable`) extended from the grant to the binding.

Either closes today's path; (2) is the one that matters once
`CapabilityIssue` is bounded.
