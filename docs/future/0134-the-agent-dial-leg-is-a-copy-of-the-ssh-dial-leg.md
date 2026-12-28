# future/0134 — the agent dial leg is a copy of the ssh dial leg

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. The two legs share one discipline (register
> before first use, reuse, stale fall-through, revoked-at-register: P4-44 for
> the agent leg) and each now pins its own copy of it. The gortyn/4.6 review
> gave the agent leg a per-peer single-flight for cold dials (F-25), and the
> ssh leg has had its own since 2026-12-26. The cost is maintenance: a fix to one
> leg that misses the other leaves two dial disciplines that claim to be
> one. Raised by the gortyn/4.6
> whole-branch review (F-95, cleanup, verified) and filed rather than done
> in that fix batch by the operator's ruling of 2026-09-23.
> **Related:** [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (decision 2, P4-44), [gortyn/phase-2 PRD](../prds/gortyn/phase-2-ssh-stream-bridge.md)
> (the dial-leg discipline), `crates/proxenos-mesh/src/ssh_agent.rs`,
> `crates/proxenos-mesh/src/ssh.rs`, `crates/proxenos-mesh/src/supervisor.rs`.

## What is duplicated

gortyn/4.3 built the `proxenos/agent/1` dial leg by copying the
`proxenos/ssh/1` one. Its own comments say so ("the `proxenos/ssh/1`
discipline, verbatim"; "the `SshDial` discipline verbatim, minus the mint").
Five pairs of sites mirror each other:

| agent (`agent.rs`) | ssh (`ssh.rs`) |
|---|---|
| `handshake` | `handshake` |
| `dial` (cache reuse, stale fall-through, fresh dial) | `dial` |
| `open_registered_stream` (register before first use, coalescing) | `open_registered_stream` |
| `AgentClient` / `EnqueuedAgentDial` | `SshClient` / `EnqueuedSshDial` |
| supervisor `Event::AgentDial` / `Event::AgentOutbound` arms | `Event::SshDial` / `Event::SshOutbound` arms |

They differ in the ALPN, the `ConnKind`, the open frame and its reply type,
and the agent arm's lack of a mint. Since the gortyn/4.6 review (`1e36bed3`,
F-25) they also differ in BEHAVIOUR: the agent arm is single-flight per peer
for COLD dials. The supervisor keeps `DialFlights` (the one in-flight
cold dial per peer and the dials parked behind it), releases the parked dials
when an `AgentOutbound` registers a canonical, and on `AgentDialSettled` for
a flight that never registered one lets them dial in parallel. The ssh arm
has no such rule: each `SshDial` without a cached connection dials its own.

**A residual the operator accepted with F-25.** After a FAILED cold flight,
the parked dials retry IN PARALLEL, unparked, so an unreachable peer costs
the n-th caller one dial timeout rather than n. If the peer recovers inside
that window, those parallel dials can recreate the burst the single-flight
exists to prevent: several connections at the key-holding seat, the ones
past its per-peer bound refused `agent-connection-limit`. It is rare,
because it needs a cold dial, concurrent first crossings, and a transient
failure that recovers within one dial timeout.

*Since 2026-12-22 (release-readiness, owed t13/23):* the two legs share the
silence test on a cached connection (`ssh::wait_heard`), and differ in a second
way. On the agent leg the `dial` row above is two functions. `reuse` holds the
cache reuse, and after a miss it sends the request back to the supervisor, which
reads the address again and dials under the peer's single flight. `dial` only
dials fresh. On the ssh leg `dial` did all three until 2026-12-26, so after a miss
it dialed from the leg: at the address it was given at the start, once per waiting
request, and also while proxd stopped. A leg generic over the kind has to decide
that too.

*Since 2026-12-26 (release-readiness):* the ssh leg has a `reuse` and a `dial` of
its own, and after a miss its request goes back to the supervisor, once per
request. Cold ssh dials are single-flight per peer. Pinned by
`ssh_requests_that_miss_together_share_one_fresh_dial` and
`ssh_sessions_started_at_once_share_one_connection`. A request that comes while such
a dial runs waits for its end, at most 30 s. When the dial has failed, that request
looks its device up again
(`a_parked_ssh_dial_ends_when_its_peer_has_left_the_member_list`). What this note
says elsewhere of an ssh arm without a single flight is how it was before. The copy
stays, so the note stays open.

*Since 2026-12-27 (release-readiness):* the legs differ in a third way, in what
follows a FAILED cold dial. An ssh request is answered by the first dial that began
after it came: the requests that came while the failed dial ran, and whose device is
still at that endpoint, share one more dial, and if that fails too, its failure is
their answer. Each waits for two dials at most, 30 s each, and for one more if the
connection it got dies or stays silent before it is answered. When a device has moved to
another endpoint, its request goes on there and keeps its count: the failure of the first
dial that began after it came is still its answer, and if it had already missed on one
connection, a second silent one ends it. Pinned by
`ssh_requests_that_wait_share_one_dial_after_a_failed_one` and
`ssh_requests_whose_shared_connection_dies_share_the_next_dials_failure`. A peer that
comes back gets one connection for all of them
(`a_target_that_comes_back_gets_one_connection_for_the_ssh_requests_that_wait`). The
agent leg still dials in parallel there, so the accepted residual above is now the
agent leg's alone.

*Since 2026-12-28 (release-readiness):* both legs look a request's device up at the same two
points. When the shared dial has failed, an agent request that waited for it looks its device
up again, as the ssh one does. And when a request's own dial registers its connection, the
loop looks once more: if the device has moved to another endpoint by then, the request ends as
unreachable with no stream opened, and the connection stays for the device that is there now.
A list that comes while the stream is being opened, at most 30 s, is still not seen by that
request. Pinned by `a_parked_agent_request_follows_its_device_to_another_endpoint`,
`a_parked_agent_request_ends_when_its_device_has_left_the_member_list` and
`a_dial_opens_no_stream_when_its_device_moved_meanwhile`.

**A known limit.** While that shared second attempt runs, a new SSH session waits for
it, up to 30 seconds, also when the machine is already back through another relay.
Before, it dialed there at once: the first new session did, and a second one waited
behind the first one's dial. A rule that dials the new address at once was tried in
#1125 and taken out again. It ran two dials to one peer at a time, and a late one could
make a session fail that would have worked. And it seldom helped: a seat notices a move
only when the relay that the mesh's directory gives for that machine changes, or when a
new member list allows or removes that relay.

## Why it matters

The review found two defects in exactly this code, and fixing them took
edits the copy made necessary. The agent leg's own copies of the ssh leg's
registration logic had only liveness tests, so the gortyn/4.6 review
(`7147ba07`, F-57) added agent twins of the ssh pins
(`supervisor_shutdown_while_agent_registration_is_queued_closes_without_opening`,
`a_fresh_agent_candidate_replaces_the_exact_canonical_that_fails_to_open`).
The single-flight (F-25) went into the agent arm only. A future change to
the dial discipline (a relay-selection rule, a new close reason, a
registration-order fix) still has to be made twice, and nothing fails if it
is made once.

## Shape of a fix

Parametrize the leg by `ConnKind` (and the per-kind open/handshake) rather
than by copy: one `dial` / `open_registered_stream` generic over a small
per-tenant trait or enum carrying the ALPN, the handshake and the reply
type. The supervisor's two event pairs collapse into one pair that carries
the kind. The house rule against premature abstraction is met: this is the
second implementer. The existing pins for both legs, and their twins, must
stay green unchanged. Both legs have the single flight now. A parametrization
must still decide one thing explicitly: what follows a FAILED cold dial (one
more shared dial for ssh, dials in parallel for the agent, with the residual
above). Folding it in silently changes a behaviour: the agent's rule given to
ssh brings back the burst past the peer's limit of four.

## Triggers

- The next change to either dial leg's discipline, including a change to
  the agent leg's single-flight or a report of its residual burst.
- A third ALPN tenant that needs a dial leg.
