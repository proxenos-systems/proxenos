| Id | Date | Decision |
|---|---|---|
| rr-coord-roles-m2-plan-1 | 2026-12-16 | Arbiter (provisional, pending the PR's review rounds): milestone 2's re-plan proceeds. An outbound stoa or inference connection waits for the supervisor's yes before it opens a stream, and that wait also ends when the supervisor's queue closes; registration inserts, checks the installed set, then starts tasks, in that order, on every protocol; a raw endpoint getter, if one is kept, sits behind its own feature that no workspace crate enables, never behind `test-seams`. [§](#rr-coord-roles-m2-plan-1--an-outbound-request-waits-for-registrations-yes-and-no-task-starts-before-the-check) |
| rr-coord-roles-plan-1 | 2026-11-17 | Arbiter (provisional, pending the PR's review rounds): the coordinator-roles part 1 build carries its PRD onto its branch in the first commit, byte-identical to the design branch at `bee63571`, so the per-item close texts and the evidence record have a home on `main`; the three ranges the operator approved by name must hash the same at every later head, and the close text goes in a new section. |
| rr-coord-roles-c-1 | 2026-11-17 | Operator: part 1's choice C is coordination only: a seat dials a keyless member, and a keyless seat dials, for `proxenos/coord/1` alone; at milestone 4 the invariant and the headline drop their C brackets whole. |
| rr-coord-roles-m1-batch-1 | 2026-11-17 | Arbiter (provisional, pending the PR's review rounds): milestone 1's arm list for the verifier's splice batch is accepted, with two pin tasks set: a literal pin for both keyless close-reason constants, each with its own splice, and the keyless-peer pins asserting the refusal they expect rather than accepting any dial error. |

### rr-coord-roles-m2-plan-1 — an outbound request waits for registration's yes, and no task starts before the check

- **Date:** 2026-12-16
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The milestone 2 re-plan at today's `main`: in what order do a connection's registration, the installed-set check and the first use of the connection run, what does an outbound request wait on, and where may a raw endpoint getter live once the seat's transport stops offering one?
- **Decision:** The plan as proposed, with these answers:
  1. An outbound stoa or inference connection registers with the supervisor and opens no stream until registration answers yes. The wait also ends when the supervisor's queue closes, as the SSH leg's does.
  2. Registration inserts the connection, checks it against the installed set, and only then starts a task for it, on every protocol.
  3. What the status listing shows for a peer known only by an outbound stoa call is stated in the commit and pinned. The pin for a refused presence connection also shows that no registry entry is left and that no connection is reported.
  4. If a raw endpoint getter is kept for the spikes, it sits behind a feature of its own that no workspace crate enables, not behind `test-seams`. No `compile_fail` guard rests on an item `test-seams` exposes.
- **Why:** The supervisor closes its queue before it drains its tasks, so a wait on the answer alone could hold up a shutdown. Inserting before the check keeps a sweep able to see the connection in between. The daemon's dev-dependencies turn `test-seams` on, so the workspace's doctest run would compile a getter placed behind it, and the guard against that getter could not hold.
- **Supersedes:** none
