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
src/endpoint/connection.rs:346-361). A refused direct dialer can receive them first. By reading
iroh and noq-proto 1.7.0 (2026-12-28, not run), the library also answers a peer's request for path
probes in that time, so a direct dialer that the seat then refuses may be able to start some (owed
t9/186).

To do it, the dialer needs a working address and port of the seat, and nothing else of the seat's:
the protocol names a seat serves are constants of the software
(crates/proxenos-mesh/src/lib.rs:192-251); iroh's dialer sends no SNI, so a dial does not disclose
the endpoint id it expects (iroh 1.5.0 src/tls.rs:91-94); the seat's certificate resolver ignores
the ClientHello (src/tls/resolver.rs:44-50); and the only check of the seat's key against an
expected id is the dialer's own (src/tls/verifier.rs:33-70), which a dialer can skip. The
handshake then gives it the seat's key, which is its endpoint id, and it can be sent the seat's
other addresses. This is a code read of iroh 1.5.0, not a run.

Measured 2026-11-26 on mac-dev (arm64, macOS 27.2.1; record T13u), ten refused direct dials a
run, each refused with code 1 after the dialer's handshake; the seat's advertised direct
addresses counted by class, no address recorded:
- the committed test (`nonmember_candidates.rs`,
  `a_direct_dialer_the_seat_refuses_counts_the_seats_candidate_frames`), whose seat is bound
  `loopback_only` (its IPv6 socket on every interface, owed t8/17), in 30 runs: the seat
  advertised one loopback and two public addresses at every dial of 29 runs, and one
  loopback and three public at every dial of the other; of the 300 dials, 260 counted three
  candidate frames, 10 (that run's) counted four and 30 counted none, and every run had a dial
  that counted frames. The cause of the third address and of the dials that counted none was not
  measured. These classes are by the test's classifier at 5242e402; under the corrected
  classifiers, single runs at 5c6246df, 92d306ed and 18401efd (2026-11-27) (record T13u) read
  one loopback, two public and no other non-global address at every dial. The other run's third
  address was not recorded, so it cannot be re-classed;
- one uncommitted run with the seat bound to the host's interfaces and iroh's portmapper
  disabled: one private-range, one shared-range (the RFC 6598 shared address space) and two public
  addresses, four candidate frames per dial.

The public addresses there needed no portmapper. The committed test's seat runs with iroh's
default, the portmapper on (proxd's endpoint builder sets no portmapper config,
crates/proxenos-ipc/src/transport.rs:627-671; iroh 1.5.0 src/portmapper.rs:35-38), so its 30
runs measured that. A seat bound to the host's interfaces with the portmapper on was not
measured; a mapped public address and port would add to them. Other hosts and networks were not
measured.

The committed test failed once on 2026-12-26, on mac-dev, in a fast gate on the tree of 8831ea75: none
of its ten dials counted a frame. Ten runs of it alone then passed. Cause open. The same happened once
on 2026-12-28, on a Mac, in a run of several crates' tests; alone the test then passed.

Candidate fixes, from a code read; none built:
- Upstream in iroh: run the admission hook before the connection is registered, or hold the
  candidates until the hook accepts; to be raised with n0 with t8/15, the report stating the
  reach above: an address and port are enough, and the dialer learns the seat's endpoint id.
- A locally vendored iroh patch holding the candidates until the hook accepts, at the two sites
  owed t8/11 names (src/socket/remote_map/remote_state.rs, on registration and on a direct
  address change); docs/future/0121 records the workspace's earlier vendoring as the precedent.
