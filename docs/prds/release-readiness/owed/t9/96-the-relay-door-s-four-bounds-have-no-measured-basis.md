# owed/release-readiness/t9/96 — The relay door's four bounds have no measured basis

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (the operator's pick, rr-arb172-answered-1)
> **Filed:** 2026-11-26 — join-r2b, from the relay door's held ADR text (ADR 0028's door amendment, rule 7), on the operator's ruling rr-arb171-answered-1; number assigned by the orchestrator

## The gap

The snapshot door's four bounds are the build's values, marked provisional
in code (`DoorBounds::PROVISIONAL`, `crates/proxenos-agora/src/door.rs:189-198`
at f30504e3):

| Bound | Value | Basis |
|---|---|---|
| Request size, capped before any parse | 16 KiB | Chosen. The code's doc says it holds a 67-member snapshot, or 59 members with capability keys (`door.rs:190-192`). |
| Read deadline, accept to a complete request | 10 s | Chosen |
| Answer deadline, the answer's write and the stream's shutdown | 5 s | Chosen |
| Live door connections on the box | 16 | Chosen |

None of the four was measured. The door's default per-source share of 4
(`DOOR_CAP_WHEN_ABSENT`, `crates/proxenos-agora/src/config.rs`) is computed
from the last: a quarter of 16. ADR 0028's door amendment, rule 7, says so
and names this item.

This item is a reading of the code and the held ADR text. Nothing in it was
measured.

## What closing it takes

1. For each bound, a measured basis, recorded in rule 7 in place of
   "chosen":
   - the request cap against the snapshot sizes real meshes send;
   - the read deadline against a join's time from accept to a complete
     request over a real relay path;
   - the answer deadline against a joining machine's read of the answer;
   - the box-wide bound against what concurrent joins need, and the door's
     memory per connection.
2. Any bound the measurement moves is changed in code with a pin, and the
   door's default share is recomputed if the box-wide bound moves.
3. Each measurement is cited by run id in rule 7's text and in this item's
   close.
