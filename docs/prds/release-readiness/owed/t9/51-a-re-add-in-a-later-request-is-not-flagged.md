# owed/release-readiness/t9/51 — a removed member's endpoint re-added in a later request is not flagged
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Before the product's public App Store release; not a Gate BETA criterion, internal or outside (rr-859-tworequest-2)
> **Filed:** 2026-11-16 — rr-phone-compose-s2 (phone-side compose S2, PR 1, #859), from the operator's rulings rr-859-tworequest-1 and rr-859-tworequest-2; number assigned by proxenos-cf

## The gap

LLM Root's approval screen warns when a new entry re-adds the endpoint of a member that the
same request removes, with a different capability key or none (rr-859-row-1, rr-859-row-2):
`ApprovalRows.endpointReadd(_:removed:)` in `ios/ProxenosRoot/ProxenosRoot/ApprovalRows.swift`
looks only at the members that request removes. The phone's record keeps nothing else to
compare against: a removed member leaves a tombstone holding only its id and last name
(`Baseline.Tombstone` in `ios/ProxenosRoot/ProxenosRoot/Baseline.swift`), with no endpoint
and no key.

So if one request removes a machine and a later request adds its endpoint back with a
different key, or with none, the later request shows a plain "New machine — keys match no
current member". A key can be dropped or swapped across two approvals with no warning on
either screen. The engine does not refuse the path in either form (rr-keyless-b-1).

The gap also accrues. Every removal signed before the fix leaves a tombstone with no endpoint
and no key, so the fix cannot flag a later re-add of that member's endpoint. Beta meshes are
test meshes; the fix should land before customers' real meshes accrue removals
(rr-859-tworequest-2).

## Candidate fix

Record a removed member's endpoint and key state when a request that removes it is signed, as
an addition to the stored record's shape, and have the re-add check read it as well as the
request's own removals. The record is written at signing in the guarded engine file, so the
change is the operator's by name, and it carries its own proofs when built.

The fix also reconciles the two matchers that compare a new entry with removed members today:
the re-add check in `ApprovalRows` and the continuity marker's match in `MembershipDiff.compute`
(#859's delta review, finding 5). Since it changes `MembershipDiff.compute`, the fix also
folds a `""` key to nil once, where `NewRow` is built, as the request's initializers do.

## Close

Closes when a re-add in a later request, of an endpoint a signed request removed, shows the
re-add warning in each case (key dropped, replaced or added), pinned by tests for each case and
for a record written before the change, and proved through splices that remove the stored
state and its read.
