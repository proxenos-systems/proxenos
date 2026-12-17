# owed/release-readiness/t13/163 — an admitted member's streams past the agent limit log one WARN each

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** fix-optimization
> **Blocking:** after 1.0: A member that keeps opening agent streams past its 64 gets one WARN per stream
> on the seat that holds the key; log volume only, each line accurate.
> **Filed:** 2026-12-16 — coordinator-roles part 1, commit 4's local check

## The gap

`refuse_open` (`crates/proxenos-mesh/src/ssh_agent.rs`) answers an agent stream past
`AGENT_PEER_STREAM_LIMIT` with `peer_stream_limit` and logs one WARN. The refusal leaves the
connection up, so a member can open another at once: the number of lines is the member's to choose.
No audit row is written for this refusal, so the line is its only record on this seat
(`docs/future/0122`).

Two lines in `crates/proxenos-mesh/src/ssh.rs` have the same shape with a narrower cause. An SSH
stream a grant admits logs one WARN when this seat's own sshd refuses the connection or does not
answer in time, so a stopped sshd logs one line per attempt.

## Bounds

- Volume only. Each line is accurate and carries no secret.
- Only a current member reaches them. A peer that has been removed, whose certificate has lapsed, or
  that holds no capability key leaves one WARN per connection (coordinator-roles part 1).
- Not this item: the key-holding seat's own agent refusals. Their WARN is unconditional by decision
  (`docs/prds/gortyn/phase-4-mesh-agent-forwarding.md`, locked decision 8), so that a flood stays
  visible once the row budget is spent.

## Candidate fix

Either, both unverified:

- The first line of a run at WARN and the rest at `debug!`, reset when a stream of that peer is next
  accepted, as the carrier check does for a connection.
- A line when the run ends that says how many were left out, so a flood stays visible.
