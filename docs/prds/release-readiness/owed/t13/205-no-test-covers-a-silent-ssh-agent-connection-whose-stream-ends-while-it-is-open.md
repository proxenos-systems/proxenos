# owed/release-readiness/t13/205 — no test covers a silent SSH-agent connection whose stream ends while it is open

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — mesh-client, found while writing P4-44c's wider text for #1015; number assigned by the orchestrator

## The gap

An SSH-agent request on a cached connection goes back for a fresh dial when its exchange fails while nothing was heard
from the peer, also on a connection that is still open (`crates/proxenos-mesh/src/ssh_agent.rs`, `cached_exchange`; gortyn
P4-44c, case (c)). No test covers that half. `an_ended_cached_agent_stream_is_a_miss_only_on_a_closed_conn` has two rows,
and in both the connection was heard. A change that answers such a request with an error in place of a fresh dial would
pass that test.

## Bounds

- The code is right as read; only the proof is missing.
- The closed half of case (c), and a connection that stays silent for 10 seconds, are both tested.

## Candidate fix

One more row in that test: nothing heard, the connection still open, the stream ends, and the request goes back. Prove it
with a splice that drops the "heard" half of the condition. Take it with the next change to `ssh_agent.rs`.
