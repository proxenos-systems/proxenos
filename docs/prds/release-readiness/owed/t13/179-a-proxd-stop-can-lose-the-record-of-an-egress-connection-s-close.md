# owed/release-readiness/t13/179 — a proxd stop can lose the record of an egress connection's close
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** second-opinion
> **Blocking:** Before 1.0 (operator, 2026-12-21).
> **Filed:** 2026-12-21 — the pre-push hook of PR #989, red on `live_macos_dns_allow_list_egress_allows`; number assigned by the orchestrator

## The gap

Each egress connection runs in a detached task (`tokio::spawn` in `crates/proxenos-sandbox/src/egress/mod.rs`
and `backend/native_macos_vm.rs`). At its end `emit_closed` (`egress/proxy.rs`) makes two writes: the
`network.connection_closed` audit event, then the end stamp on the `network_connections` row.

proxd's stop (`crates/proxenos-daemon/src/main.rs`) waits for its connection tasks and for `agent_work`,
then closes the store. Nothing there waits for the egress tasks. By reading, a stop that lands between the
two writes leaves the row in flight for good, and one that lands before both loses the audit event too.

The same test was red twice on macOS, each time in the pre-push hook. On 2026-12-21 (PR #989) the audit log
held the close with its bytes and the row did not. On 2026-12-01 (PR #882) it read "got 0 uploaded".

## Bounds

- Read from the code. No run has shown that the stop is the cause of either red.
- In the #989 red the second write was lost. A write that fails logs an ERROR, and that test's output has none.
  The #882 red also fits `owed/release-readiness/t13/13`: a tunnel that ends uncleanly records 0 bytes.
- The `network.connection_allowed` event is written before the tunnel opens, so that a connection was made
  is on record. What can be missing is its end, its duration and its byte counts.
- The Linux and Windows tiers serve egress in detached tasks too, so the reading holds there; both reds
  were on macOS.
- A plain tunnel does not watch proxd's stop, only a `.mesh` one does (`splice`). By the same reading, a
  plain tunnel still open at the stop gets no close event.

## Candidate fix

First a test that shows it: hold a connection's closing writes, stop proxd, read the store. Predicted on
today's code: held between the two writes, the audit event is there and the row is in flight; held before
both, there is no close event at all. If it reads otherwise, this item's cause is wrong.

Then make the stop wait, within a bound, for the egress tasks before `store.close()`, as it does for
`agent_work`, and tell a plain tunnel to end at the stop, or an open one spends the whole bound. A wait
added to the live test alone would hide the gap.
