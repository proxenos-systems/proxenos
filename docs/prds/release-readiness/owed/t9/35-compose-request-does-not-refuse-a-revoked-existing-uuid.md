# owed/release-readiness/t9/35 — `compose-request` does not refuse an `--existing` uuid the installed snapshot lists as revoked

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** The first phone-driven revocation ceremony (operator ruling rr-beta2-sync-13,
> 2026-11-06): before it, no installed snapshot carries a revocation list.
> **Filed:** 2026-11-15 — rr-docs-lane-e, the candidate fix that owed t1/05 deferred, filed on the
> release-readiness review session's audit (rr-r6-t1-05-1); number assigned by proxenos-cf
> **Fixed:** 54868807e4f986374f0d63d395cffde705b7f64d (2026-12-30) — shipped spikes/iroh-mesh/src/ceremony.rs::resolve_existing; deviation none; pin spikes/iroh-mesh/tests/compose_mint.rs::an_existing_member_that_was_revoked_refuses_and_writes_no_request; run 20261231-084015Z-93977-000000 MET 1/2; applies when the installed snapshot carries a revocation list

## The gap

Owed t1/05 (on `release-readiness/beta-2`) traced it: the re-root runbook's certs-only re-mint
builds its request from every member uuid in the installed snapshot, each passed to
`mesh-root compose-request` as `--existing`, and that member view includes revoked-but-carried
certs. The composer's revoked skip covers only `--new-root`, so on that path nothing leaves a
revoked uuid out (`spikes/iroh-mesh/src/bin/mesh_root.rs`; the trace in t1/05 §The gap).

t1/05's ruled fix is a STOP line in the runbook. Its second candidate, a refusal in the composer
itself, was deferred to the first phone-driven revocation ceremony (rr-beta2-sync-13): the phone's
signing library signs snapshots with no revocation list today, so a phone-signed snapshot lists
none, and the phone already refuses a tombstoned or non-member `--existing` uuid at import.

## What is owed

`mesh-root compose-request` (in `spikes/iroh-mesh`) refuses an `--existing` uuid that the
installed snapshot lists as revoked, with a test that proves it discriminates. Due before the
first phone-driven revocation ceremony puts a revocation list into an installed snapshot.

## What shipped

`resolve_existing` gets the snapshot's revocation list and refuses a uuid on it by name, before the
request is written. The runbook's STOP line stays: it finds a revoked member before the composer
runs. `--transition` still takes revoked members, whose rows its operator strips by hand.
`--new --adopt` with a revoked machine's old keys is not looked at here: the phone's review names
the member that last held each key before anything is signed, for the keys given up since that
phone's record began, and leaves the decision to the person.

## Related

- `owed/release-readiness/t1/05` (on `release-readiness/beta-2`): the gap, its bounds and the
  ruled STOP line.
- Operator ruling rr-beta2-sync-13 (the rulings ledger); the release-readiness review's ruling
  rr-r6-t1-05-1 (its ledger row rides the release-readiness review's own fragment).
