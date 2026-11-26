# owed/release-readiness/t8/14 — A removed seat sees its old peers as timed out, not as refusing it, over a relay
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-11-26 — the seat-refusal lane, from its dialer-side read
> **Blocking:** None; at the release cut, unfixed, it converts to a docs/future minor item (rr-seat-refusal-removed-seat-1).

A seat that a membership change removes keeps dialing its old peers. Before the seat-side
refusal of owed t8/11, a peer refused such a dial after the handshake, at its admission hook, with
close code 1 and the reason `unauthorized: endpoint not in mesh membership`
(crates/proxenos-ipc/src/transport.rs:453-457). A dial that connected before the refusal arrived
reset that peer's redial attempt to 0 (crates/proxenos-mesh/src/supervisor.rs:3196-3201), and
attempt 0 redials at once (supervisor.rs:4599-4605, `backoff_delay`).

Now a peer leaves a relay-carried dial from a non-member unanswered (t8/11). Over a relay the
removed seat's dial to that peer times out instead (about 30 s: the dialer's wait in record
T13u), and a failed dial raises the redial attempt (supervisor.rs:3203-3211), so `backoff_delay`
paces the next redial from 1 s, doubling to a 60 s cap. Direct dials are unchanged: they still
reach the hook and get code 1.

What the removed seat's mesh status shows depends on whether it was connected when it was removed.
A member's epoch sweep closes each of its connections to the removed seat with code 2 and the
reason `revoked` (supervisor.rs:2378-2396, crates/proxenos-mesh/src/presence.rs:191-193); the
removed seat observes that close (the test at supervisor.rs:6524-6539) and records it as the
peer's gone reason (supervisor.rs:3245-3253, :4586-4588), which mesh status reports
(supervisor.rs:4062-4064). A failed dial writes no record (supervisor.rs:3203-3211), and the
record changes only on a presence change (supervisor.rs:4551-4553), so a seat connected at its
removal keeps showing `peer_closed(code=2, reason="revoked")` (presence.rs:58) for those peers.
The records are held in memory only (supervisor.rs:1350, :5056): a seat that was offline at its
removal, or has restarted since, holds none for those peers, and its mesh status shows them as it
would an offline peer.

Production code reads the refusal's `unauthorized:` prefix in one place, `classify_deny`
(supervisor.rs:1141-1150): it classes a relay's refusal by an `entitlement:` or `unauthorized:`
prefix, which agora's access check sends (crates/proxenos-agora/src/access.rs:376-377); for an
`unauthorized:` refusal the class changes only the reason the status display shows
(supervisor.rs:1938-1944). That is the relay's own refusal,
which t8/11 does not change. The search: `git grep -n -F 'unauthorized:' 00bb3ef1 --
'crates/*.rs'`, paths under `tests/` dropped, 23 lines: supervisor.rs:1144 reads it; the others
send it, describe it in a comment, or sit in a `mod tests` (access.rs from :471, supervisor.rs
from :5450).

So over a relay, a removed seat that was offline at its removal, or has restarted, cannot tell
from mesh status that the mesh removed it; one connected at its removal shows `peer_closed(code=2,
reason="revoked")` for the peers that swept it. The changelog says so
(`changelog.d/seat-refusal-removed-seat.md`). The line numbers here are at 00bb3ef1, and what this
item says of the removed seat's mesh status is a code read, not a run.

Candidate fixes, none built:
- The removed seat learns of its removal from the membership: a snapshot that no longer lists
  its own endpoint id says so, and mesh status could report it. Through the coordinator the
  removed seat does not get that snapshot: the coordinator closes a departed member's session
  before any notify (crates/proxenos-mesh/src/coord_server.rs:409-416) and a non-member's new
  session at entry (coord_server.rs:392-396).
- A signed removal notice delivered by the coordinator or relay.
