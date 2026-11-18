# owed/release-readiness/t8/05 — Nothing in the repo holds a relay to its clock contract
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** before public launch: A relay that boots with its clock far ahead drops every
> member as expired and does not recover in band; the only defence is a README contract that
> nothing in the repository checks, which is all an outside self-hoster of agora gets, and the
> same outage on a public relay reaches every mesh on it (rr-owed-gates-1117-1).
> **Filed:** 2026-10-21 — T8.3 (B2), the PR's /review delta

`crates/proxenos-agora/README.md` states a box contract: the box clock is
synced before agora starts, meaning its system unit orders after
`time-sync.target` and a wait unit is enabled. It is the relay's only defence
against a boot clock far off: a boot clock far ahead drops every member as
expired, which does not heal (a clock far behind heals since T8 D2(b),
`owed/release-readiness/t8/03`).
The repo carries no agora unit and no check that a deployed relay meets the
contract. `tools/m105a/stand-up.sh` launches agora directly, but it is a
disposable loopback rig, not a deployment.

Bounds: since t8/03 landed (T8 D2(b)), a relay heals a clock that was
behind on its own, for certs minted with `not_before = 0` as Root mints them. A relay whose clock runs far ahead still drops every member
as expired, with no in-band recovery: the contract is its only defence against
that half. The coordinator's order constraint covered the ceiling's
behind-clock lockout; whether it lifts is the coordinator's and the
operator's call. The proxd sibling, the Linux user unit ordering, is
`owed/release-readiness/t8/02`.

Candidate fixes, all in-repo:
- an agora startup assertion: refuse to start, or WARN loudly, while the
  system reports the clock unsynchronized (for example, the
  `NTPSynchronized` property), or while the clock reads earlier than the
  build's own timestamp;
- t8/03 landed (T8 D2(b)); it covers only the behind half.
