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

*Dated note (2026-11-17, rr-owed-verify, on the arbiter's word):* the titled gap is fixed
(8ea57b2e, 2026-10-29; PR #788, merged f1888fc2, 2026-10-30) and proved to discriminate at main
024850cb: splice A (`84116f8e62b6e729`, a failed row returns at once) discriminate
`20261118-001900Z-60255-000000` MET, 1 selected / 1 failed, first at the test file's
`engine.rs:888` (`engine::a_session_close_revokes_every_root_past_a_failed_one`); splice B
(`3a6b0dc936a9800f`, a failed walk returns at once) `20261118-001906Z-61003-000000` MET, 1 / 1,
at `engine.rs:964` (`engine::a_session_close_revokes_every_root_past_a_failed_walk`); control
`20261118-001649Z-32809-000000` VIOLATED, 3 selected / 3 passed (`proxenos-capabilities::integration`;
the batch is in `results/transcripts/T13s/`, where these rows are not one of the record's criteria).
The item stays Owed for the snapshot exit alone, which §Bounds now names; §The gap is kept as filed.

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

Narrowed 2026-11-17: the per-root loop is fixed (the dated note above). What remains is the
snapshot exit.

- It needs the snapshot read itself (`list_by_session`) to fail during the session close. The
  function then returns before any root, the kernel WARNs and closes the session, and every grant
  bound to it stays live (found by rr-t13-11's adversarial read, 2026-10-29). Since
  owed/release-readiness/t13/11 the session is sealed first, so later mints are refused, but the
  grants it already held are not revoked.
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
