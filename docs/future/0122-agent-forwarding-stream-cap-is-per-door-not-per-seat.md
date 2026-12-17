# future/0122 — the agent-forwarding stream cap is per DOOR, not per seat

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking, and deliberately a two-way door. P4-45 caps each
> forwarding door at `AGENT_DRIVEN_LIMIT = 32` concurrent driven connections,
> one stream each, and pins it strictly below the key-holding seat's
> `AGENT_PEER_STREAM_LIMIT = 64` with a const assertion — so ONE sandbox can
> never exhaust its seat's allowance at the key-holding seat, which is exactly
> what P4-45 claims. Each sandbox gets its own door, so a seat running three
> forwarding sandboxes can present up to 96 streams to one key-holding seat and
> the sandboxes begin refusing each other's stream opens with
> `peer_stream_limit`. Raised 2026-09-19 by the gortyn/4.3 code review and
> verified against the tree at `21c4cf69`.
> **Related:** [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (P4-45), `crates/proxenos-sandbox/src/agent.rs` (`AGENT_DRIVEN_LIMIT`),
> `crates/proxenos-mesh/src/ssh_agent.rs` (`AGENT_PEER_STREAM_LIMIT`).

## What it is not

It is not a security boundary failure. The refusal is graceful and typed, the
key-holding seat's own bound holds exactly as specified, and no authority
crosses. The per-peer **turn** semaphore separately lets at most ONE request
per requester seat reach the upstream at a time, so 96 streams are 96
mostly-idle slots rather than 96 concurrent signatures — what contends is
stream slots, not signing work. (A cancelled request's detached verdict can
outlive its turn, holding a pending-sign permit until it finishes: the PRD's
decision 12 as amended by the gortyn/4.6 review.)

## Why the obvious fix is the wrong direction

The tempting shape is "derive the key-holding seat's limit from the dialing
seat's sandbox count" — say `32 + 16` per launched sandbox. It cannot be done
safely: `AGENT_PEER_STREAM_LIMIT` is enforced AT the key-holding seat, per
peer, and is that seat's defence against the dialing one. The key-holding seat
has no sandboxes of its own to count, so it would have to learn the count from
the dialing seat — declared on the wire, or inferred from distinct
`sandbox_id`s in open frames. Both are peer-chosen, which lets a buggy or
hostile peer size its own quota, and both collide with the tenant's own rule
that the attestation slot is must-ignore, seat-attested and NEVER authority.

The sound inversion is to lower the DIALING seat's per-door cap so the seat's
total stays under the key holder's bound (`64 / active forwarding sandboxes`),
which needs nothing from the wire. It is not free: P4-45's guarantee is
currently a compile-time const assertion and this makes it runtime; a door
already driving 32 connections cannot be retracted when another sandbox
launches, so the bound is transiently exceeded anyway unless launches start
refusing; and it couples the agent door to sandbox lifecycle.

## What a reasonable number would even be

Nothing measured supports a different one today. An agent connection is held
by an `ssh` process for its lifetime, and ControlMaster multiplexing collapses
repeated git operations against one host into a single connection, so a
sandbox's realistic peak is single digits — gortyn/3.4 observed **7** brokered
signs, and 32 is already about four times that. At realistic per-sandbox load
the 64 bound covers roughly eight concurrent forwarding sandboxes.

That makes the interesting case diagnostic rather than dimensional: reaching
64 most likely means `ssh` processes are LEAKING inside sandboxes and holding
agent connections open, not that genuine demand grew. The right first response
to a report is to look for stuck clients, not to raise the cap.

## Recognizing it in a report

Fixed 2026-09-19 as part of raising this, because the failure was previously
invisible on the machine the operator is sitting at: a remote open refusal now
emits a WARN at the DIALING seat naming the sandbox, the target seat and the
relayed reason. Its message today reads `the key-holding seat refused this
seat's agent stream; the connection is closed and will not be re-opened`
(fields `sandbox_id`, `peer_device_uuid`, `reason`; `agent/forward.rs`, the
`ForwardOpenError::Refused` arm of `cross`). Before that, only the key-holding
seat logged — on a different machine — and the dialing seat left just an
`agent.request` row. Per-REQUEST refusals stay unlogged there deliberately: a
client walking its keys produces them normally and they would drown the
terminal case.

So a report of this looks like: a sandbox's `git` or `ssh` failing to sign
with no local explanation, and that WARN on the dialing seat carrying
`reason = peer_stream_limit`. The DIALING seat's `agent.request` row records
the same reason. The key-holding seat writes NO audit row for this refusal:
the over-bound stream is refused in the mesh layer's accept loop before any
handler exists for it (`crates/proxenos-mesh/src/ssh_agent.rs`, `refuse_open`), so
its only trace there is a `mesh` WARN, `agent stream over the per-peer bound;
refusing peer_stream_limit`, naming the peer's endpoint (hex) and the cap.
There is therefore no row to join on the correlation id. Join the dialing
seat's row to that WARN by time and endpoint.
*Corrected 2026-09-23 (the gortyn/4.6 whole-branch review, F-77).* This
paragraph said the audit rows carry the same reason on both seats, joinable on
the correlation id, and quoted an earlier wording of the dialing seat's WARN.

**A residual the operator accepted (the same review, F-16).** The over-bound
refusal is judged in the mesh layer and never reaches the handler.
`refuse_open` checks the wire (a violation resets), then the open's grammar
(`malformed`), then gives the bound's reason. Since F-16 it judges an open
at the bound in that order, like any other open. It never asks the policy
questions a handler would ask first: whether the peer is a member whose
cert has lapsed (the mesh layer's membership `contains` is time-blind,
`docs/future/0120`), and whether the target is this seat. So a lapsed
member, or a self-dial, that reaches the 64-stream bound is told
`peer_stream_limit` rather than `peer_not_member` or `self_dial`, and no row
is written for it on the key-holding seat. This predates the review and is
accepted as a residual. The refusal is still typed and final, nothing is
served, and the member's other refusals and the sweep carry the membership
fact.

*Corrected 2026-11-30: since `future/0120`'s fix, the transport hook refuses a lapsed member's handshake and the sweep closes its connections within a tick of its lapse, so this residual is reachable only by a member whose streams were open across that instant.*

*Corrected 2026-12-16 (coordinator-roles part 1, `rr-coord-roles-refusal-log-1`): a lapsed member that reaches the bound is no longer told `peer_stream_limit`. The mesh layer checks the requester before any open-time answer, so it gets none. The self-dial half of this residual is unchanged.*

## Revisit trigger

The first `peer_stream_limit` refusal observed on the fleet. gortyn/4.6
collects fleet agent-forwarding data (P4-56), so the trigger has somewhere to
fire; until one appears, a coefficient would be invented rather than measured.

## The host agent door is one more door (gortyn/4.4, 2026-09-20)

Everything above counts a seat's SANDBOX doors. gortyn/4.4 adds the HOST agent
door (`agent/host_door.rs`): a config-declared socket beside the daemon's IPC
socket, served through the same `open_door` handle, so it carries the same
`AGENT_DRIVEN_LIMIT = 32` per-door cap and the same const assertion keeps that
one door below the key-holding seat's `AGENT_PEER_STREAM_LIMIT = 64`. It is
ANOTHER door beside the seat's sandbox doors, not a share of one: a seat
running its host door and two forwarding sandboxes can present up to 96 streams
to one key-holding seat, exactly as three sandboxes can, and the host door's
requests then contend for the same per-peer slots — a `peer_stream_limit`
refusal on the host door would look to the operator like their own shell's
`ssh` failing while a sandbox is busy.

Nothing about the analysis above changes: the key-holding seat's bound holds,
no authority crosses, and the sound inversion is still a lower per-door cap on
the DIALING seat. No coefficient is invented here for the host door either,
and the revisit trigger is untouched — a first `peer_stream_limit` row on the
fleet, from any door.

## The upstream permits are shared fairly, with a reserve (gortyn/4.6, 2026-09-23)

The gortyn/4.6 whole-branch review (F-19) gave the key-holding seat's
daemon-wide cap on upstream agent connections (SR-1's 128) a fair-share rule
with a reserve. Each peer's share is 32, one door's worth (the per-door cap
above). A peer below its share takes a permit whenever one is free. A peer at
or past its share takes one only if at least 32 permits stay free after the
take, and is otherwise refused `upstream_unavailable`.

For this item that means a seat running several doors is NOT held to one
door's worth while the fleet is quiet: it keeps its full 64-stream bound, and
`peer_stream_limit` stays the refusal it meets first. It meets
`upstream_unavailable` instead only when the key-holding seat's free permits
are down to the reserve, which is other peers' load, not its own. On the
dialing seat that reason arrives as a per-REQUEST refusal, which the dialing
door does not log. The diagnosis above is unchanged, and so is the direction
of any fix to the per-door cap.
