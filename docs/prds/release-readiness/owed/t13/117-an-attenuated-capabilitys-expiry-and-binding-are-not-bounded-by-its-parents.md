# owed/release-readiness/t13/117 — an attenuated capability's expiry and binding are not bounded by its parent's

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** Not blocking; no gain in v1. Only the owner's sessions can
> attenuate, and the same sessions can issue a capability with the same grant
> and no expiry directly, since `CapabilityIssue` is unbounded in v1 (ADR 0007
> D2), so the path adds no authority today. Trigger: a bounded
> `CapabilityIssue` (a delegated or attenuated issue right, the first
> non-owner seat).
> **Filed:** 2026-11-29 — the first delta review of #890 (the host ssh relay fix, owed/release-readiness/t13/14), outside that item's scope; number assigned by the orchestrator

## The gap

`attenuate` bounds only the grant. Read from the code at 6243b62c, not
measured:

- **Expiry.** `CapabilityEngineImpl::attenuate`
  (`crates/proxenos-capabilities/src/engine.rs`) refuses a parent that is
  already revoked or expired, then gives the child the expiry its caller
  asked for, none included; nothing bounds it by the parent's. `check` reads
  only the capability's own `revoked_at` and `expires_at`: no ancestor's
  expiry is read, and a parent's expiry moves nothing that would reach a
  child. So a child with no expiry, or a later one, outlives an expiring
  parent. Both live doors that re-judge a held capability wait on that
  capability's own expiry: the host ssh relay (owed/release-readiness/t13/14)
  and the egress tunnels (owed/release-readiness/t13/04).
- **Binding.** A child's binding is not tied to its parent's either; that
  half is tracked in future/0175.
- Revocation is not affected: a parent's revocation reaches every descendant
  through the store's cascade, whatever its binding or expiry.

`docs/architecture/invariants.md`'s "`attenuate` IS bounded — child `≤`
parent" is written for the `Attenuable` order of the grant.

## Bounds

- Owner-scoped: only the parent's owning user can attenuate it.
- No authority is gained in v1: the same sessions can issue a capability with
  the same grant, any binding and no expiry directly (`CapabilityIssue` is
  unbounded, ADR 0007 D2).
- A revoke of the parent, or the close of the session it is bound to on a
  clean close (a crash leaves it unrevoked: future/0175), still reaches every
  child.
- Nothing here was measured; the reading above is from the code.
- *Added 2026-12-24:* a live PTY attach re-judges its `SandboxExec` too
  (owed/release-readiness/t13/219), and waits on that capability's own expiry, as the other two doors do.

## Open decisions

- **Expiry:** whether a child's expiry is bounded by its parent's at
  `attenuate`, or `check` judges the ancestors' expiry, or neither, and what
  the live relays and tunnels then wait on.

## Related

- foundation/phase-2's non-goals put "capability expiry via delegated
  revocation chains beyond immediate parent-child" out of v1
  (`docs/foundation/phase-2-capability-system.md`). It concerns revocation
  chains, not a child's own expiry, and is related, not the same claim.
