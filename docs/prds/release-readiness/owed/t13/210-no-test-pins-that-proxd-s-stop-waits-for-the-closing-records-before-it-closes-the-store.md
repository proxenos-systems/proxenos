# owed/release-readiness/t13/210 — no test pins that proxd's stop waits for the closing records before it closes the store

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — PR #1020's delta review, raised on `owed/release-readiness/t13/179`; number assigned by the orchestrator

## The gap

proxd's stop waits up to 2 seconds for its egress connections' closing records and then closes the store
(`crates/proxenos-daemon/src/main.rs`: `wait_for_closing_records`, later `store.close()`). No test covers that order.
The tests that `owed/release-readiness/t13/179` cites are in the sandbox crate and call the wait themselves
(`egress/stop_tests.rs`, `stop`), so they never see where `main.rs` calls it. If the call moved below
`store.close()`, or went away, they would all stay green and closing records could be lost again.

`main_drains_agent_producers_and_writers_before_closing_the_store_on_every_platform` checks the order of five other
statements in that part of `main.rs`. The wait is not one of them.

## Bounds

- The code is right as read; only the proof is missing.
- What the wait does once it is called is tested: a close held before or between its two writes, an open tunnel, and a
  write that hangs.

## Candidate fix

Unverified. Move the end of the stop, from the wait to `store.close()`, into one function, and test that function: hold
one egress connection's work, start the function, and check that the store is still open; release the work, and check
that the store closes. Prove it with a splice that calls the wait after `store.close()`.

Adding the wait to the existing test's list is smaller, but that test is a hand-written reader of the source, so a change
to it needs the operator's approval first. Take either with the next change to proxd's stop.
