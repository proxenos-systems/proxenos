# owed/release-readiness/t13/114 — the handshake deadline's dial-bound checks name each dial site by hand

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** fixed in the PR that adds the next mesh dial site, the join step's door client
> (the operator's pick of 2026-11-29).
> **Filed:** 2026-11-29 — PR #867's second delta review, from the operator's pick of that date; number assigned by the orchestrator

## The gap

`INBOUND_HANDSHAKE_DEADLINE` (`crates/proxenos-ipc/src/transport.rs`, owed t13/108) is set equal to
proxenos-mesh's `DIAL_BOUND`. Its doc says proxenos-mesh asserts at compile time that its dial
bound, and each per-call dial bound (stoa, ssh, ssh-agent, inference), is not above the
deadline. Those five checks are written by hand, one beside each bound. A new mesh dial site
with a bound of its own gets no check unless its author adds one, and nothing fails when no
one does.

What was read at 5d3d0c4a: no non-test mesh dial site in `crates/` falls outside the five. The
search ran over every tracked non-test `*.rs` file under `crates/` (test modules after
`#[cfg(test)] mod` left out), for `.dial(`, `dial_with_relay(`, `.connect(addr` and
`connect_with(`. Outside `crates/`, the same patterns hit spike and tool binaries that are not
workspace members and do not ship (`spikes/iroh-mesh`, nine hits through this transport and one
raw iroh; `spikes/context-delta` and `tools/iroh-interop`, raw iroh; each raw dial under its own
timeout) and one SQLite pool in `ee/`.
- coordinator.rs and supervisor.rs (presence) dial under `DIAL_BOUND`.
- stoa.rs dials under `CALL_TIMEOUT`.
- ssh.rs, ssh_agent.rs and inference.rs each dial under their `FIRST_FRAME_TIMEOUT`.
- The egress `.mesh` branch (`proxy.rs`) uses ssh's dialer.
- `grants/spike.rs` is test-only.
- transport.rs's two hits are `dial` and `dial_with_relay` themselves.
- The two `connect_with` hits are SQLite pools.

*(2026-12-25: the coordinator client now dials with `dial_coordination(`, still under
`DIAL_BOUND`, so a new search needs that pattern too.)*

*(2026-12-29: a seat now gives up a handshake whose first message came by relay after 10 seconds,
below these bounds on purpose, so the checks do not cover a dial by relay to a seat.)*

No agora or app code dials the mesh. The join step's door client, the next dial site, does not
exist yet.

## What is owed

A check that covers a new dial site without its author knowing to add one. The candidate is a
source-read test in proxenos-mesh asserting that every non-test file holding a mesh dial also
holds an assertion against `INBOUND_HANDSHAKE_DEADLINE`, with a splice that removes one
assertion to prove it discriminates. The PR that adds the join step's door client fixes this
item.

#887's closed record and owed t13/108's close text are not changed by this item.
