# future/0136 — the agent sweep recomputes a peer's coverage once per served key

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. Each sweep asks the key-holding seat's handler
> `retains_key` once per key a connection has served, and every call resolves
> the peer and recomputes that peer's whole covered-key set from the grant
> set. The answer is correct; the work is repeated. Raised by the gortyn/4.6
> whole-branch review (F-105, cleanup, verified) and filed rather than done in
> that fix batch by the operator's ruling of 2026-09-23, because the fix widens
> the mesh crate's `AgentHandler` seam.
> **Related:** [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (decision 7, the sweep's agent clause), `crates/proxenos-mesh/src/supervisor.rs`
> (`agent_coverage_close`, `sweep`, `recheck_agent_conn`),
> `crates/proxenos-daemon/src/mesh_ssh_agent.rs` (`KernelSshAgentHandler::retains_key`).

## What is repeated

`agent_coverage_close` asks `served_keys.iter().any(|k| !h.retains_key(peer,
set, k))` for every serving agent connection on every sweep, and on the
record-time re-check. `KernelSshAgentHandler::retains_key` resolves the peer to
its requester (a membership and cert-expiry read) and then calls
`covered_signing_keys_against` for that requester, which walks the grant set's
signing records, only to test one fingerprint against the result. A
connection that has served k keys pays k resolutions and k full coverage
computations per sweep; the set is the same each time.

Today k is small (a seat's agent holds a few keys) and sweeps run on installs,
wakes and ticks, so the cost is not measurable against the sweep's other work.
It grows with keys per connection and with the number of serving connections,
and it runs on the supervisor's single loop.

## Shape of a fix

Either widen the seam to answer a connection at once — for example
`retains_keys(peer, set, &[key_fp]) -> bool`, resolving and computing coverage
once and testing every served key against it — or have the supervisor ask once
per connection for the covered set and compare locally. Both keep the seam's
one question (does this connection still hold only covered keys?) and neither
changes what closes: `agent_coverage_close`'s attribution (a lapsed cert is
`revoked`, a lost key `grant-revoked`, F-15) reads the same answer. The sweep
and record-time pins in `supervisor.rs`'s agent tests carry over unchanged.

## Triggers

- Seats serving many keys per connection, or many serving agent connections.
- Any other change to the `AgentHandler` seam, which should take this with it.
