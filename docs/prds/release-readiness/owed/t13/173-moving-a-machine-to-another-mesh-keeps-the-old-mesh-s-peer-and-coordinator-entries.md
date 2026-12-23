# owed/release-readiness/t13/173 — moving a machine to another mesh keeps the old mesh's peer and coordinator entries

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-17 — mesh-keys-doc, the /review of #964; read in the code, not run
> **Fixed:** PR #1017 (2026-12-22) — shipped docs/user/adding-a-machine.md::relay_urls; deviation wider than the candidate, the guide also names relay_urls, lan_discovery and ssh_agent_forward_seat; pin none a user guide text, which no test can pin; run none; applies when always

## The gap

To move a machine to another mesh, the user guide says to run `proxd leave`, then join (`docs/user/adding-a-machine.md`,
"What `proxd join` refuses"). `proxd leave` keeps `config.toml` and its `[mesh]` table
(`crates/proxenos-daemon/src/join.rs`, `leave`). The table must stay for the join, which reads its `verifier_policy`,
`[mesh.entitlement]` and `relay_selection` (`join.rs`, `join`), and the join says to add only the printed lines the file
does not already have. So the old mesh's `[[mesh.peers]]` and `[[mesh.coordinators]]` entries stay beside the new
mesh's, and the guide says nothing about them.

## Bounds

- The guide only; no code change is implied.
- Joining the SAME mesh again is not affected: its entries are the same mesh's.
- `relay_selection` can filter the new mesh's relays to none: the join keeps only the signed relays whose name it
  lists (`crates/proxenos-daemon/src/join/config_lines.rs`, `printed`), and then prints no coordinator entry.
- What the stale entries do is not checked. Assumed: dials to machines that are not members of the new mesh, which
  fail.

## Candidate fix

Shipped as proposed, with `relay_urls`, `lan_discovery` and `ssh_agent_forward_seat` added.
