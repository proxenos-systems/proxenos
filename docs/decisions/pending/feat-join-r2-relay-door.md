| Id | Date | Decision |
|---|---|---|
| rr-join-r2-epoch-order-1 | 2026-11-15 | Arbiter: the relay door's first-run vehicle (test-only, serving nowhere) may check a submission's epoch before the root's signature, with the timing signal stated; the order itself stays an open plan-2 decision. [§](#rr-join-r2-epoch-order-1--the-door-vehicles-epoch-check-before-the-signature) |

### rr-join-r2-epoch-order-1 — the door vehicle's epoch check before the signature

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The join ceremony's relay-door plan (plan 2, not approved) checks the root's signature, then the epoch, before any certificate. The first run's door is a vehicle for measurements, built in `proxenos-agora` and constructed only by test code; it serves nowhere. `proxenos-mesh-cert` offers no signature-only check, and the run may not edit it, so the vehicle compares the snapshot's claimed epoch with the installed epoch and the floor before the full verification. Is that order acceptable for the vehicle, and is the stated effect complete?
- **Decision:** Accepted for the test-only vehicle alone, with the claim corrected. A forged epoch only refuses its own submission, with the one refusal, so the order changes no answer. It is a timing signal, though: a holder of a valid paid voucher for the root, with no root signature, is refused before any signature work when its epoch is at or below the installed epoch (or below the floor), and after the signature check otherwise, so by trying epochs it can learn the installed epoch and the floor. Under plan 2's order only root-signed bytes reach that comparison. The signal's size is unmeasured. The commit message and the code comment say this. The first-run report states that step 7's measured cost is for this order, and lists the order as a plan-2 decision still open for the operator: a signature-only check in `proxenos-mesh-cert`, or acceptance of the timing signal. The door's placeholder event source stays only while test code alone constructs the door, and never reaches a build's start-up path.
- **Why:** The reorder touches a security step of an unapproved plan. It is acceptable in a vehicle that serves nowhere, provided its timing effect is stated rather than understated, and the shipped order is decided with the plan.
- **Supersedes:** none
