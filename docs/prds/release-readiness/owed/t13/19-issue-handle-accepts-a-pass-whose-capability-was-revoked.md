# owed/release-readiness/t13/19 — issue_handle accepts a pass whose capability was revoked after its check

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: A credential-handle row and a `handle.issued` row can land after the
> session closed. The handle is unusable, since each use re-validates its revoked capability.
> Record only. The item's first candidate is about three lines (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — rr-t13-11's local review round (the fixer pass's skipped finding, F3); arbiter ruling rr-t13-11-7: owed, no code in that PR; number confirmed by proxenos-cf

## The gap

`BrokerImpl::issue_handle` validates the `CapabilityCheckPass` it is handed
with `validate_pass_authorizes`
(`crates/proxenos-credentials/src/broker.rs`), which reads the capability and
matches its grant kind but never looks at `revoked_at`. A pass obtained before
a revoke still mints a handle after it. The async launch reaches this: it
mints its `CredentialUse`, checks it (the pass), and if its session closes
before `issue_handle`, the seal (owed/release-readiness/t13/11) and the
cascade revoke that capability, and the handle row and its `handle.issued`
row still land for the closed session.

## Bounds

- The handle is unusable: `use_handle` re-validates its authorizing
  capability on every call (CLAUDE.md §Credentials), and that capability is
  revoked. No authority outlives the session; what is wrong is a handle row
  and a `handle.issued` minted after the close, so "a closed session mints
  nothing" was too broad: the rule reads "mints no capability" (operator
  ruling rr-t13-11-9, 2026-10-29).
- Any pass whose capability is revoked between its check and
  `issue_handle` reaches it, not only the async launch.

## Candidate fixes (unverified)

- F3a: `validate_pass_authorizes` also refuses `CredentialError::NotAuthorized`
  when the capability's `revoked_at` is set. About 3 lines plus a broker test.
  A check-to-insert race remains: no lock spans the read and the handle
  insert.
- F3b: the handle insert under the capability engine's seal read side, which
  closes the race but couples the broker to the engine's lock (design).
