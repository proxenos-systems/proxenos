# owed/release-readiness/t8/15 — A prober on a seat's relay can still tell the seat is online
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-11-26 — the seat-refusal lane, from its stateless-answer measurement
> **Blocking:** None (the operator's ruling rr-seat-refusal-t813-2, 2026-11-26): not a release gate.

A seat leaves a relay-carried dial from a non-member unanswered before the handshake (owed
t8/11), so an ordinary dialer cannot tell that seat from an offline one. A crafted packet can.
The seat's QUIC layer, noq, answers some packets statelessly in its endpoint's packet handling,
before any `Incoming` reaches proxd's accept loop: a long header with an unsupported version
draws a Version Negotiation, and an Initial whose destination connection id is under 8 bytes draws
an Initial CONNECTION_CLOSE (noq-proto 1.5.0 src/endpoint.rs:172-204 and :478-487, :707-719).
iroh carries a relay-delivered datagram to noq and carries the answer back over the relay. proxd
has no switch for either: the Version Negotiation keys only on a server config being set, and the
early close has no switch of its own: it too needs a server config, and gives way when the
endpoint is saturated against `max_incoming` (noq-proto 1.5.0 src/endpoint.rs:443-448, :457).

Measured 2026-11-26 at iroh 1.5.0 on mac-dev (record T13u), through an in-process relay:
- the committed test `a_wrong_version_probe_through_the_relay_draws_a_version_negotiation`
  (nonmember_candidates.rs), against a proxd seat (`bind_endpoint`), draws one Version
  Negotiation; its control, the committed test
  `a_garbage_initial_through_the_relay_draws_no_answer`, asserts that a garbage Initial draws
  none. A red there after an iroh or noq
  update is a result to record.
- a throwaway probe, never committed as buildable code (its source is kept in record T13u's
  transcripts), against a raw iroh seat that ignores every incoming dial:
  an unsupported-version probe drew one 55-byte answer and a 4-byte-DCID Initial one 77-byte
  answer, three of three runs each, and each time the relay later told the prober when the seat
  left; a short header to a random connection id and a garbage Initial drew none.
The answers carry no address.

What a prober needs: the seat's endpoint id and admission to the seat's relay. What it learns:
that the seat is online, and later the relay's notice when it leaves. Not an address, a
connection or any data. invariants.md's mesh bullet states the limit.

Candidate fixes, none built: upstream in noq or iroh, an option to suppress stateless answers on
relay paths; or a vendored patch. To be raised with n0 beside t8/13, the report carrying
t8/13's reach as corrected: an address and port are enough.
