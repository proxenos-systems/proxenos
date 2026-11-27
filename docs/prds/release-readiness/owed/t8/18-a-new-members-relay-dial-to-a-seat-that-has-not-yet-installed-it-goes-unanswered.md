# owed/release-readiness/t8/18 — A new member's relay dial to a seat that has not yet installed it goes unanswered
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-11-27 — the seat-refusal lane, from #880's delta review
> **Blocking:** None (rr-arb185-answered-1).

A seat leaves a relay-carried dial from a non-member unanswered, before the handshake (owed
t8/11). A member's relay dial to a seat that has not yet installed the membership that adds it
is also left unanswered: within that dial a later retransmit can connect (the probe's C8 lines in
record T13u, measured with a raw iroh 1.5.0 seat, not proxd), and past it the member waits out
its redial backoff, where it used to be refused and redial at once.
