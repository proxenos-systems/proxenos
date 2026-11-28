# owed/release-readiness/t9/99 — A revocation signed on the phone reaches the relay only when a person carries the file to a seat, and nothing confirms it

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** the public store release: settled by then, either built or accepted with the limit stated to users (the operator's pick, rr-door-relay-lag-1). NOT a relay running the door for testing.
> **Filed:** 2026-11-28 — join-r2b, from #867's first review round (the security review), on the operator's filing (rr-door-relay-lag-1); number assigned by the orchestrator

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

## The gap

ADR 0028's door amendment, rule 3, now states the lag. A relay that has not seen a later
snapshot cannot tell an endpoint a snapshot adds from one a later snapshot revokes. So an
endpoint a revocation removed can bring a lagging relay forward to the snapshot that names it,
and that relay admits it until a current member's snapshot arrives. Seats refuse it throughout.

How the revoking snapshot reaches a relay today:

- The phone signs the new snapshot and exports it as a file, which a person carries to a seat.
  The phone's side was not read for this item; it is stated as the item was filed.
- A seat that holds a snapshot newer than the relay's is told so on its next poll of the
  coordinator, and sends it (`SendMeYours`, then a `Publish`: the poll's reconciliation arm in
  `crates/proxenos-mesh/src/coordinator.rs`). It does so on every poll while the relay stays
  behind, without a limit.
- Nothing tells the person who revoked whether any relay holds the revocation.

## The direction

The operator's direction: the phone itself delivers the snapshot to the relay, retries, and
shows the person one of three states: pending, delivered, or not delivered.

## Sized, not designed

Every form of it changes the root app's egress rule and who the door accepts. The candidates:

- an HTTPS path on the relay. It is smaller if the relay library's route hook is opened, either
  upstream or in a vendored copy, which is decided together with owed t9/100;
- the door over QUIC from the phone;
- the phone only asking the relay what it holds.

A free relay (one with no door) is covered by none of them.

## Next

Its own plan and ADR, a security review, and the guard-script edits, each put to the operator by
name.
