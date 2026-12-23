# owed/release-readiness/t13/116 — A member coordinator that never answers stalls that client's polling

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** After 1.0.
> **Filed:** 2026-11-29 — the mesh-revocation lane (K1), from its third local review round (a pre-existing finding, read, not run) and the operator's pick; number assigned by the orchestrator
> **Fixed:** PR #1015 (2026-12-22) — shipped crates/proxenos-mesh/src/coordinator.rs::ANSWER_LIMIT; deviation the limit is 75 s for one whole exchange, a chosen margin above the two 30 s waits a coordinator allows itself and not measured, so on a link slower than about 35 kbit/s an answer for a mesh of 1,000 members that used to arrive late is now cut, and the same limit covers a Notify read, which has its own test (a_member_coordinator_that_never_finishes_a_notify_is_closed_at_the_limit), and the tests run on a stand-in connection; pin crates/proxenos-mesh/src/coordinator.rs::a_member_coordinator_that_never_answers_a_request_is_closed_at_the_limit; run 20261222-121642Z-42275-000000 MET 0/1; applies when always

## The gap

Everything below is READ, not run, at c078fc44 on the mesh-revocation branch. A coordinator client's
request writes its frame and then waits for the answer with no time limit
(`crates/proxenos-mesh/src/coordinator.rs`, `request`: `read_frame` after `write_frame`). The read of
a Notify stream the coordinator opens is the same. A session in either read leaves it in only three
ways: the answer arrives, the connection is lost, or the client is cancelled. Since `owed/release-readiness/t13/92`'s
fix there is a fourth: once per poll interval the session re-checks the gate, which closes it when
the coordinator is no longer a member or its path transits a relay outside the ceiling.

None of these fires for a coordinator that stays a member, keeps its connection open, takes a
request (or opens a Notify stream) and never answers. That client then makes no further poll and
gets no newer member list or directory rows from that coordinator, until the connection drops or the
seat restarts. Other sources still feed the seat's one install gate: another coordinator, an inbound
publish, the snapshot file. Nothing a non-member can do reaches this state.

## What is owed

A time bound on a coordinator request's answer and on a Notify read, chosen on a stated basis, so a
member that never answers ends the session and the client redials with its backoff, with a pin that a
member coordinator that never answers is closed after the bound and dialed again.

## Related

- `owed/release-readiness/t13/92` (a removed coordinator's client stops; its re-check covers a
  non-member's held read, not a member's).
