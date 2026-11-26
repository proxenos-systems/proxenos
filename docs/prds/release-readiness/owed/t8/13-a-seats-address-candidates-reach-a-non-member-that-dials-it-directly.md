# owed/release-readiness/t8/13 — A seat's address candidates reach a non-member that dials it directly
> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Filed:** 2026-11-26 — the seat-refusal lane, the remainder of owed t8/11 after its relay-carried fix
> **Blocking:** None (the operator's ruling rr-seat-refusal-t813-2, 2026-11-26): not a release gate.

A seat leaves a relay-carried dial from a non-member unanswered before the handshake (owed
t8/11, closed for that case). A direct dial carries no endpoint id before the handshake, so it
still goes to the handshake and meets the admission hook in iroh's `after_handshake`, after iroh
has registered the connection and queued the seat's address candidates on it
(crates/proxenos-ipc/src/transport.rs, `early_admission`; iroh 1.5.0
src/endpoint/connection.rs:346-361). A refused direct dialer can receive them first.

To do it, the dialer must already hold a working address and port of the seat and its endpoint
id: what it gains is the seat's other addresses.

Measured 2026-11-26 on mac-dev (arm64, macOS 27.2.1; record T13u), ten refused direct dials a
run, each refused with code 1 after the dialer's handshake; the seat's advertised direct
addresses counted by class, no address recorded:
- the committed test (`nonmember_candidates.rs`,
  `a_direct_dialer_the_seat_refuses_counts_the_seats_candidate_frames`), whose seat is bound
  `loopback_only` (its IPv6 socket on every interface, owed t8/17), in 30 runs: the seat
  advertised one loopback and two public IPv6 addresses at every dial of 29 runs, and one
  loopback and three public at every dial of the other; of the 300 dials, 260 counted three
  candidate frames, 10 (that run's) counted four and 30 counted none, and every run had a dial
  that counted frames. The cause of the third address and of the dials that counted none was not
  measured;
- one uncommitted run with the seat bound to the host's interfaces and iroh's portmapper
  disabled: one private-range, one shared-range (the RFC 6598 shared address space) and two public
  addresses, four candidate frames per dial.

The public addresses there needed no portmapper. A seat with the portmapper on (iroh's
default, and production's) was not measured; a mapped public address and port would add to
them. Other hosts and networks were not measured.

Candidate fixes, from a code read; none built:
- Upstream in iroh: run the admission hook before the connection is registered, or hold the
  candidates until the hook accepts; to be raised with n0 with t8/15.
- A locally vendored iroh patch holding the candidates until the hook accepts, at the two sites
  owed t8/11 names (src/socket/remote_map/remote_state.rs, on registration and on a direct
  address change); docs/future/0121 records the workspace's earlier vendoring as the precedent.
