# owed/release-readiness/t8/11 — A seat's address candidates reach a non-member that completes a handshake through a shared relay
> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Filed:** 2026-11-23 — the relay-qad build lane, from an in-process measurement
> **Fixed:** PR #880 (2026-11-26) — shipped: a seat leaves unanswered, with iroh's `ignore` and
> before the handshake, a dial that a relay attributes to an endpoint id its admission hook
> refuses (crates/proxenos-ipc/src/transport.rs, `early_admission` over the hook's one membership
> decision, `refuses_non_member`), so a non-member whose dial a relay attributes to it completes
> no handshake and is sent no candidate (measured with an in-process relay), while a dial that a
> relay attributes to an id the hook admits, rightly or not, goes to the handshake and the hook,
> as a direct dial does; deviation: a direct dial still reaches the hook after registration and is
> filed as owed t8/13, and a prober on the seat's relay can still tell the seat is online (owed
> t8/15) (the full list is in record T13u's block); pins:
> `a_relay_dialer_the_seat_does_not_admit_is_left_unanswered` and
> `early_admission_leaves_only_a_relay_attributed_non_member_unanswered`, proved by splices S-a
> (the early check removed), S-c (a poisoned set admits) and S-e (`refuse` for `ignore`) at
> daaca000, a measurement commit of e414e9e1's tree: `20261126-175353Z-42199-000000`,
> `20261126-175407Z-56757-000000`, `20261126-175440Z-92459-000000` and
> `20261126-175444Z-95965-000000` MET, controls `20261126-175505Z-18377-000000` and
> `20261126-175528Z-47800-000000` VIOLATED (record T13u)
> **Blocking:** Gate RELEASE (REL-9; rr-t811-header-1): closed by the seat-side refusal of
> relay-carried dials from non-members before the handshake (rr-t811-prehandshake-2), or by an
> upstream iroh release that holds a connection's candidates until the admission hook accepts
> it. What the refusal leaves, the direct dial, is then filed under its own header.

Below this header is the item as filed on 2026-11-23 (a5e65324), before the fix, except where a
line says otherwise; its line numbers are those of the commits it names.

A seat refuses a non-member only after the QUIC handshake completes, in iroh's after-handshake
hook (crates/proxenos-ipc/src/transport.rs:425-447 at b5932d3e). iroh 1.4.1 registers an
accepted connection with its socket before that hook runs (iroh src/endpoint/connection.rs:346-361),
and the registration queues the seat's local candidates on the connection
(src/socket/remote_map/remote_state.rs:407-409). An in-process test
(crates/proxenos-agora/tests/coord/nonmember_candidates.rs at 9f0e6e60) dialed a seat through an
in-process relay from non-member endpoints: in 300 refused dials over 30 runs on one macOS arm64
machine, 297 counted one candidate frame before the refusal closed the connection and 3 counted
none. The order is a race that the seat's candidates usually win. The test counts frames, not
addresses; its seat had its IPv4 socket bound to loopback and its IPv6 socket not confined
(`loopback_only` confines only the IPv4 socket, owed t8/17), and its address set also held the
in-process relay's URL. Noted 2026-11-26 (record T13u): that address set was not measured at
9f0e6e60; at 5242e402 a seat bound with the same arguments advertised one loopback and two or
three public addresses.
Re-measured 2026-11-24 (record T13t): at iroh 1.5.0, 298 of 300 refused dials counted 3
candidate frames and 2 counted none, and three runs with main's 1.4.1 lock counted 3 at every
dial. The count changed at both versions, and the cause was not measured.

To do it, the dialer needs the seat's endpoint id and a path to the seat: in practice a relay
that admits both of them (on a multi-tenant relay, any device the relay admits, including a
removed member's device while a relay still admits it: on a free relay, until its certificate
expires), or the same local network. Endpoint
ids are known to former members, to the relay operator, to anyone holding an artifact that lists
them, and to any device that has shared a local network with a seat that announces itself: a seat
announces its endpoint id over mDNS by default on every platform except macOS
(crates/proxenos-daemon/src/mesh.rs:26-46; crates/proxenos-mesh/src/lib.rs:253-263).

Today a seat's candidates are its local addresses, plus a public address and port when its
router grants a port mapping: iroh's portmapper is on by default (iroh src/endpoint.rs:788-797)
and a mapped address becomes a direct address (src/socket.rs:1834-1844). Once relays serve
QUIC address discovery (t8/09), they include the seat's public address and port wherever the
probe succeeds.

The operator accepted this exposure for now with a disclosure line and no ADR change
(rr-q2-answer-1). It gates the release (rr-t811-header-1). The chosen fix is the seat-side
refusal below, built in proxd as its own change after this one; no vendored iroh fix is planned,
and the item is still to be raised with n0, narrowed to the direct dial (rr-t811-prehandshake-2).

Candidate fixes, from a code read; no fix was built (the seat-side no-IP-transport form ran
once as the test splice S1, run 20261121-091334Z-58161-000000, where every refused dial counted
zero candidate frames):
- The chosen fix (rr-t811-prehandshake-2), built in PR #880:
  proxenos-ipc's accept loop, which holds each `Incoming` from `endpoint.accept()` before the
  handshake (crates/proxenos-ipc/src/transport.rs:900 at 00bb3ef1), refuses one whose
  relay-attributed endpoint id (`IncomingAddr::Relay`, below) the membership does not admit, by
  the same set lookup the admission hook makes (`refuses_non_member`, transport.rs:435 at
  00bb3ef1), with `Incoming::refuse()` (iroh src/endpoint/connection.rs:175); built with
  `Incoming::ignore()` instead (:192), the operator's pick (rr-seat-refusal-ignore-1). It needs
  no iroh change. That id is the relay's attribution, which TLS has not verified at that point;
  iroh-relay stamps it from the sending client's endpoint id (iroh-relay 1.5.0
  src/server/client.rs:540-547), which the client proved in the relay handshake
  (src/protos/handshake.rs:234-247, :288-325). A direct dial carries no id before the handshake, so
  the same-network path still leaks. Whether a refused relay dial then receives no candidate
  frame is to be measured in that change; the test above uses relay-only dialers.
- Upstream: run the admission hook before the connection is registered, or hold candidates
  until the hook accepts. `EndpointHooks` offers no earlier incoming hook: `before_connect` is
  outgoing-only (src/endpoint/hooks.rs:69-85). For a relay-carried dial, though, the accept path
  knows the dialer's endpoint id before the handshake: `Incoming::remote_addr()` returns
  `IncomingAddr::Relay { url, endpoint_id }` (src/endpoint/connection.rs:62-71, :204), an id the
  relay attributes and TLS has not yet verified. A direct dial carries none until the
  handshake. `Builder::addr_filter` filters what address lookup
  publishes (src/endpoint.rs:619-629), not the candidates a connection carries, which come from
  the endpoint's direct addresses (remote_state.rs:1110-1116).
- Seat-side, in proxenos-ipc: bind the seat with no IP transport, so it has no candidates to
  advertise. That closes the leak and also ends every direct link between members, LAN included:
  all traffic rides the relay. proxenos-ipc reaches no per-connection candidate control, since
  iroh does not expose the underlying QUIC connection (src/endpoint/connection.rs, the public
  API of `Connection`).
- A locally vendored iroh patch, a candidate only, not planned (rr-t811-prehandshake-2): hold
  the candidates until the hook accepts. iroh adds them at two sites
  (src/socket/remote_map/remote_state.rs:409, on registration, and :501, when the endpoint's
  direct addresses change), and the hook's `Connection` takes its paths from the registration
  (src/endpoint/connection.rs:346-361). docs/future/0121 records the workspace's earlier
  vendoring of iroh as the precedent.
- Relay-side, same-root forwarding, an open design item: a relay forwards a datagram to any
  connected destination (docs/future/0190-a-free-relay-tier-design-input.md §12, residual risk a),
  and forwarding only between endpoints of one root would stop a device reaching a seat outside
  its mesh, but not a removed device that still holds the mesh's root; a root-signed revocation
  note delivered to the relay, also open, would close the rest
  (docs/decisions/0012-zero-knowledge-boundary.md:158-163).
