# owed/release-readiness/t8/05 — Nothing in the repo holds a relay to its clock contract
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Filed:** 2026-10-21 — T8.3 (B2), the PR's /review delta

`crates/proxenos-agora/README.md` states a box contract: the box clock is
synced before agora starts, meaning its system unit orders after
`time-sync.target` and a wait unit is enabled. It is the relay's only defence
against the T8.3 lockout: a boot clock far behind drops every member at the
boot install, and the agora does not heal (`owed/release-readiness/t8/03`).
The repo carries no agora unit and no check that a deployed relay meets the
contract. `tools/m105a/stand-up.sh` launches agora directly, but it is a
disposable loopback rig, not a deployment.

Bounds: the coordinator tracks an order constraint until this or t8/03 lands.
No relay takes a build with the ceiling until the relay heal lands, or until
that relay's unit has been verified against the contract. The proxd sibling,
the Linux user unit ordering, is `owed/release-readiness/t8/02`.

Candidate fixes, all in-repo:
- an agora startup assertion: refuse to start, or WARN loudly, while the
  system reports the clock unsynchronized (for example, the
  `NTPSynchronized` property), or while the clock reads earlier than the
  build's own timestamp;
- or make the contract moot by landing t8/03 (the relay heal).
