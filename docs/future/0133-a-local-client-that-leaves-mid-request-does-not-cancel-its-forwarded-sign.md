# future/0133 — a local client that leaves mid-request does not cancel its forwarded sign

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. Ruled a stated residual beside the gortyn/phase-4
> PRD's decision 12 rather than a fix (the gortyn/4.6 whole-branch review,
> F-22, the operator's ruling of 2026-09-23). An agent door awaits its
> forwarded request inline and does not watch its local socket while it
> waits, so a client that closes mid-request leaves the remote request
> pending until the key-holding seat's upstream answers. The upstream may be
> waiting on a human. Nothing is authorized that was not already asked for,
> the per-requester turn allows one such orphan per seat at a time, and
> stopping the sandbox or proxd ends it.
> **Related:** [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (decision 12 and its residual; decision 7), `crates/proxenos-daemon/src/agent/forward.rs`
> (`cross`), `crates/proxenos-daemon/src/agent.rs` (the local door's
> `round_trip` calls).

## What happens

The forwarding door (`agent/forward.rs`) runs one request at a time per
local connection. For a message that crosses, it awaits `cross` inline and
reads nothing from the local socket until the key-holding seat K answers.
Only the door's biased stop arm, which fires on sandbox teardown or daemon
shutdown, drops a pending forward. A client that exits or closes its socket
in the meantime is not noticed. Until K's upstream answers:

- the dialing seat R keeps the connection's driven slot (one of
  `AGENT_DRIVEN_LIMIT`);
- K keeps the pending request, the requester seat's TURN, one of the
  `AGENT_PENDING_SIGN_LIMIT` pending-sign permits, and the stream's upstream
  agent connection.

If the upstream is prompting a human and the human approves, both seats
record the request `served`, for a signature written to a socket nobody
reads. The local sandbox door (phase 3's, `agent.rs`) has the same shape
around its `round_trip` calls. The per-requester turn makes it worse on the
tenant, because an orphan also delays that seat's next request at K.

## Why not a plain EOF watch

The natural fix races the pending request against a read of the local
socket and resets the stream on EOF, so K cancels (a reset while a request
is pending CANCELS it, per the PRD's terminal table). But a read returning
EOF only says the client shut down its WRITE side. A client may send its
request, half-close, and still read the reply. Nothing in the agent protocol
forbids that, and a door that cancelled such a client would refuse honest
work. The watch has to tell a peer that
has gone entirely from one that half-closed: POLLHUP-style readiness rather
than a read.

## Shape of a fix, and what to settle first

- A local-socket watch in both doors' pending arms that fires only on a
  full peer close, then `reset()`s the stream (the forwarding door) or
  drops the upstream connection (the local door).
- Measure POLLHUP (and Linux's POLLRDHUP) on a Unix stream socket whose peer
  half-closes versus closes, on macOS and Linux alike. They are not
  documented to agree.
- The VM tiers reach the door through the in-guest relay over vsock port
  52007 (one number on both VM tiers), not a Unix socket the client holds. What
  the door sees when a guest client leaves depends on the relay forwarding
  that close, so the watch needs a rule per tier or a relay-level signal. Since
  owed/release-readiness/t13/218 the relay closes its vsock in both directions
  once an agent client is gone, on both VM tiers.
- The cancellation must keep P4-25: a use already spent at the verdict
  stays spent, and no terminal `agent.request` row is written for the
  cancelled request.

## Triggers

- A fleet report of a stuck forwarded request, a held pending-sign permit,
  or a requester seat whose requests queue behind one that never completes.
- Any upstream that prompts per signature on a key-holding seat. Today's
  fielded K (odin-dev) runs a stock non-prompting `ssh-agent`.
- Work on either door's pending arm for another reason: fold this in.
