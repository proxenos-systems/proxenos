# owed/release-readiness/t13/19 — issue_handle accepts a pass whose capability was revoked after its check

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: A credential-handle row and a `handle.issued` row can land after the
> session closed. The handle is unusable, since each use re-validates its revoked capability.
> Record only. The item's first candidate is about three lines (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — rr-t13-11's local review round (the fixer pass's skipped finding, F3); arbiter ruling rr-t13-11-7: owed, no code in that PR; number confirmed by proxenos-cf
> **Fixed:** PR #998 (2026-12-21) — shipped crates/proxenos-credentials/src/broker.rs::issue_handle; deviation the check is in issue_handle alone and not in validate_pass_authorizes as F3a has it, because that function also guards enroll, rotate and revoke, and an expired capability is refused too, which the item did not ask, and a revoke or an expiry between the check and the insert still leaves an unusable handle row; pin crates/proxenos-credentials::issue_handle_with_a_pass_whose_capability_was_revoked_is_rejected; run 20261222-053117Z-52913-000000 MET 1/1; applies when always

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

## Shipped

`issue_handle` refuses with `NotAuthorized` when the capability behind its pass has been revoked, or
has expired, since the check that made the pass. No handle row and no `handle.issued` row is written.

The race the item names stays: no lock spans the check and the insert, so a revoke or an expiry that
lands between them still leaves a handle row. Such a handle is unusable, since each use checks its
capability again. F3b, the insert under the engine's lock, would close it and is not built.

The cited runs, at 5fa718f6 on macOS, predictions frozen first. Two tests, each run:
`issue_handle_with_a_pass_whose_capability_was_revoked_is_rejected` and
`issue_handle_with_a_pass_whose_capability_has_expired_is_rejected`. Control
`20261222-053112Z-52693-000000` VIOLATED, 2 passed. Splices, each MET at the predicted assertion:

- the check for a revoke is removed: `20261222-053117Z-52913-000000`, 1 passed, 1 failed;
- the check for an expiry is removed: `20261222-053122Z-53404-000000`, 1 passed, 1 failed.
