# owed/release-readiness/t8/11 — A seat's address candidates reach a non-member that completes a handshake through a shared relay
> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Filed:** 2026-11-21 — the relay-qad build lane, from an in-process measurement
> **Blocking:** Gate RELEASE (REL-9): closed by a vendored iroh fix that holds a connection's
> candidates until the admission hook accepts it, or by an upstream iroh release with that order
> (rr-t811-header-1).

A seat refuses a non-member only after the QUIC handshake completes, in iroh's after-handshake
hook (crates/proxenos-ipc/src/transport.rs:425-447 at b5932d3e). iroh 1.4.1 registers an
accepted connection with its socket before that hook runs (iroh src/endpoint/connection.rs:346-361),
and the registration queues the seat's local candidates on the connection
(src/socket/remote_map/remote_state.rs:407-409). An in-process test
(crates/proxenos-agora/tests/coord/nonmember_candidates.rs at 81f4d53b) dialed a seat through an
in-process relay from non-member endpoints: in 300 refused dials over 30 runs on one macOS arm64
machine, 297 counted one candidate frame before the refusal closed the connection and 3 counted
none. The order is a race that the seat's candidates usually win. The test counts frames, not
addresses; its seat was bound to loopback and advertised one loopback address.

To do it, the dialer needs the seat's endpoint id and a path to the seat: in practice a relay
that admits both of them (on a multi-tenant relay, any device the relay admits, including a
removed member's device while a relay still admits it: on a free relay, until its certificate
expires), or the same local network. Endpoint
ids are known to former members, to the relay operator, to anyone holding an artifact that lists
them, and to any device that has shared a local network with a seat that announces itself: a seat
announces its endpoint id over mDNS by default on every platform except macOS
(crates/proxenos-daemon/src/mesh.rs:26-46; crates/proxenos-mesh/src/lib.rs:253-263).

Today a seat's candidates are its local-network addresses. Once relays serve QUIC address
discovery (t8/09), they include the seat's public address and port.

The operator accepted this exposure for now with a disclosure line and no ADR change
(rr-q2-answer-1). It gates the release, with a vendored fix planned in its own lane and the item
raised with n0 (rr-t811-header-1).

Candidate fixes, from a code read (nothing built):
- Upstream: run the admission hook before the connection is registered, or hold candidates
  until the hook accepts. iroh 1.4.1 has no earlier hook that knows the remote: `before_connect`
  is outgoing-only (src/endpoint/hooks.rs:69-85), and the remote's endpoint id is first known at
  `after_handshake` (hooks.rs:87-89). `Builder::addr_filter` filters what address lookup
  publishes (src/endpoint.rs:619-629), not the candidates a connection carries, which come from
  the endpoint's direct addresses (remote_state.rs:1110-1116).
- Seat-side, in proxenos-ipc: bind the seat with no IP transport, so it has no candidates to
  advertise. That closes the leak and also ends every direct link between members, LAN included:
  all traffic rides the relay. proxenos-ipc reaches no per-connection candidate control, since
  iroh does not expose the underlying QUIC connection (src/endpoint/connection.rs, the public
  API of `Connection`).
- A locally vendored iroh patch, not built: hold the candidates until the hook accepts. iroh adds
  them at two sites (src/socket/remote_map/remote_state.rs:409, on registration, and :501, when
  the endpoint's direct addresses change), and the hook's `Connection` takes its paths from the
  registration (src/endpoint/connection.rs:346-361). docs/future/0121 records the workspace's
  earlier vendoring of iroh as the precedent.
- Relay-side, same-root forwarding, an open design item: a relay forwards a datagram to any
  connected destination (docs/future/0190-a-free-relay-tier-design-input.md §12, residual risk a),
  and forwarding only between endpoints of one root would stop a device reaching a seat outside
  its mesh, but not a removed device that still holds the mesh's root; a root-signed revocation
  note delivered to the relay, also open, would close the rest
  (docs/decisions/0012-zero-knowledge-boundary.md:158-163).
