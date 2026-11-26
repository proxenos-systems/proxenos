# owed/release-readiness/t8/14 — A removed seat sees its old peers as timed out, not as refusing it, over a relay
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-11-26 — the seat-refusal lane, from its dialer-side read
> **Blocking:** None; at the release cut, unfixed, it converts to a docs/future minor item (rr-seat-refusal-removed-seat-1).

A seat that a membership change removes keeps dialing its old peers. Before the seat-side
refusal of owed t8/11, a peer refused such a dial at its admission hook with close code 1 and the
reason `unauthorized: endpoint not in mesh membership`, and the dialing seat's presence machine
displayed it: an INFO `conn_closed` line with that code and reason, and the reason in that
peer's mesh status (crates/proxenos-mesh/src/supervisor.rs, the presence redial and
`gone_reason`).

Now a peer leaves a relay-carried dial from a non-member unanswered (t8/11). Over a relay the
removed seat's dial to that peer times out instead, after the dialer's QUIC idle timeout (30 s by
noq's default), and its log shows a DEBUG `mesh dial failed` with `timed out`. Its mesh status
shows that peer as an offline peer would look, not as a refusal. A search of `crates/` at
0656bc33 on 2026-11-26, for `CLOSE_ADMISSION_REJECT`, a comparison of a close code with 1 and the
reason text, found the sites that send the refusal (proxenos-ipc's admission hook, agora's
access check) and tests, and no code that branches on either; so only what the removed seat's
owner is shown changes. Direct dials are unchanged: they still reach the hook and get code 1.

So a removed seat's owner, over a relay, cannot tell from mesh status that the mesh removed the
seat. The changelog says so (`changelog.d/seat-refusal-removed-seat.md`).

Candidate fixes, none built:
- The removed seat learns of its removal from the membership it already receives: a snapshot that
  no longer lists its own endpoint id says so, and mesh status could report it.
- A signed removal notice delivered by the coordinator or relay.
