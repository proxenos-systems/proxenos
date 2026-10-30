# owed/release-readiness/t13/15 — a session-close revoke stops at its first root error

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Filed:** 2026-10-25 — the adversarial read of owed/release-readiness/t13/04's fix (finding F7, pre-existing); filed on the arbiter's ruling rr-t13-04-7 the same day

## Shipped (the item stays Owed)

The release-readiness audit-attribution branch (`release-readiness/audit-attribution`,
2026-10-29, with future/0156; the operator's ruling rr-audit-attribution-5 folded it in)
fixes the first candidate. `revoke_session_capabilities` tries every root, keeps the
first error and returns it after the last root. A root whose walk fails is logged at
ERROR and skipped. A root whose rows fail stays revoked: its bump fires and its other
rows are still appended (future/0156's revoke-wins order). Pinned by
`a_session_close_revokes_every_root_past_a_failed_one` (a failed row) and
`a_session_close_revokes_every_root_past_a_failed_walk` (a failed walk). Residual, unfixed: a failing
`list_by_session` snapshot still returns before any root (§Bounds, second bullet). The
kernel's WARN-and-close and the "refuse to report the session closed" candidate are
unchanged.

## The gap

`CapabilityEngineImpl::revoke_session_capabilities`
(`crates/proxenos-capabilities/src/engine.rs`, its per-root loop) revokes
each root's subtree in turn and returns at the FIRST error: a
`mark_descendants_revoked` failure, or a `capability.revoked` audit append
that fails after its subtree committed. The roots after it stay live.

The kernel's session close (`crates/proxenos-kernel/src/dispatch/mod.rs`
~376) logs a WARN on that error and closes the session anyway. `check`
compares binding ids only and never asks whether the bound session is open,
so the remaining session-bound grants keep passing under a closed session.
A launch's egress, mesh-dial, agent and credential authority is among them.
Their live egress tunnels survive too, by design, since t13/04 cuts on a
refusal, not on the revoke call.

## Bounds

- It needs a store or audit fault during the session close. On the happy
  path every root is revoked.
- The first failing root's own subtree is revoked if its store write
  committed and only the audit append failed. Otherwise it is untouched.
- The same holds one step earlier: when the snapshot read itself
  (`list_by_session`) fails, the function returns before any root, the
  kernel WARNs and closes the session, and every grant bound to it stays
  live (found by rr-t13-11's adversarial read, 2026-10-29; since
  owed/release-readiness/t13/11 the session is sealed first, so later mints
  are refused, but the grants it already held are not revoked).
- Nothing retries: there is no later sweep of a closed session's grants.
  The WARN is the only record of what remains.

## Candidate fixes (unverified)

- Attempt every root and collect the errors, returning the first (or a
  summary) only after the loop.
- Or revoke all of the session's roots in one store transaction, then
  append the audit rows. That moves the failure to all-or-nothing.
- Either way, the session close could refuse to report the session closed
  while live grants remain. That is a decision for the follow-up, since it
  touches `session.closed`'s ordering.
