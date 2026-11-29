# owed/release-readiness/t13/117 — an attenuated capability's expiry and binding are not bounded by its parent's

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** Gate RELEASE (T13: the item names T13's lane as owner; its fate under REL-9): A
> child capability made by `attenuate` keeps working after its parent expires, and may carry a
> binding its parent does not have, so "`attenuate` is bounded (child ≤ parent)" holds for the
> grant and not for a capability's expiry or binding (rr-k2-delta1-picks-1).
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
- **Binding.** The attenuate door
  (`crates/proxenos-kernel/src/dispatch/capabilities.rs`) checks that the
  caller's user owns the parent; the child's binding is whatever the caller
  names (`session`, `task:<id>` or `user`), bound to the caller's own session
  for `session`. Nothing ties it to the parent's binding, so a child may be
  bound differently from its parent, to another session or to the user.
  The pin `closing_the_session_that_holds_the_parent_cuts_a_live_ssh_relay`
  (t13/14) records this behaviour as it is.
- Revocation is not affected: a parent's revocation reaches every descendant
  through the store's cascade, whatever its binding or expiry.

`docs/architecture/invariants.md`'s "`attenuate` IS bounded — child `≤`
parent" is written for the `Attenuable` order of the grant.

## Bounds

- Owner-scoped: only the parent's owning user can attenuate it.
- A revoke of the parent, or the close of the session it is bound to, still
  reaches every child.
- Nothing here was measured; the reading above is from the code.

## Open decisions

- **Expiry:** whether a child's expiry is bounded by its parent's at
  `attenuate`, or `check` judges the ancestors' expiry, or neither, and what
  the live relays and tunnels then wait on.
- **Binding:** which bindings a child may take relative to its parent's, and
  what that leaves of the cross-session pin in t13/14.
