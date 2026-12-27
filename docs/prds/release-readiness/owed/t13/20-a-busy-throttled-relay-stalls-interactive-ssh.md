# owed/release-readiness/t13/20 — a busy throttled relay stalls interactive ssh past its bounds

> **Status:** Owed
> **Kind:** design-input
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (REL-6, T8: the N2 and N3 derivation, T8.2): On a capped free-tier
> relay a user's interactive ssh stalls 7 to 10 s behind a bulk transfer at 125 kB/s and a dial
> fails outright at 50 kB/s (where the 10 s silence bound also cuts live sessions). The operator
> chose to document the limit (rr-operator-3058). Open until T8.2 has measured ssh with one and
> with three bulk transfers, and T8.8 and T8.9 show the approved words to users
> (rr-owed-gates-1117-1).
> **Filed:** 2026-10-29 — release-readiness t13-12 builder (the rate-limited relay rig behind owed/release-readiness/t13/12's silence bound, the operator's ruling rr-t13-12-4; the number assigned by the release-readiness coordinator)

## The gap

The BASIC relay tier will cap each client connection's relayed upload (`client_rx`, N2, with its
burst N3; `t8-free-relay-tier.md`), and T8.2 derives N2 from ssh-interactive, signing and
inference-stream traffic. A rig measurement taken for t13/12 shows that under load, interactive
latency through a capped relay is set by the queue in front of the limiter, not by the rate, and
that at 50 kB/s an ssh dial fails outright.

**The rig:**
- a local iroh-relay with `client_rx` limited;
- relay-only endpoints;
- one cached connection doing the ssh-shaped exchange: a 32-byte open frame, an 800-byte decision;
- a bulk transfer on another connection to the same peer;
- 10 exchanges per case;
- `crates/proxenos-agora/tests/coord/relay_liveness.rs`,
  `measure_the_cached_exchange_through_a_rate_limited_relay`.

**Results** (mac-dev, 2026-10-29):

| `client_rx` | Load | Decision p50 / max |
|---|---|---|
| none | idle or bulk | ≤ 2 ms |
| 125 kB/s | idle | 0 / 85 ms |
| 125 kB/s | bulk dialer → target | 9.3 / 9.9 s |
| 125 kB/s | bulk target → dialer | 7.3 / 9.5 s |
| 50 kB/s | idle | 0 / 99 ms |
| 50 kB/s | bulk dialer → target | 7.2 / **46.0 s** |
| 50 kB/s | bulk target → dialer | 8.9 / **39.4 s** |

- **The queue:** about 1-2 MB sits ahead of the limiter (9.9 s × 125 kB/s ≈ 1.2 MB;
  46 s × 50 kB/s ≈ 2.3 MB).
- **At 50 kB/s the decision outruns both 30 s bounds:** proxd's `FIRST_FRAME_TIMEOUT` and the
  `proxenos-ssh` client's `PRESWITCH_TIMEOUT`. So an ssh dial to a peer busy on another connection
  fails, whatever t13/12's cache handling does.
- **The same queue delays even a transport ACK** on the cached connection: its first receive took
  up to 7.6 s at 125 kB/s and 19.9 s at 50 kB/s. That is why t13/12's silence bound is 10 s and
  not 5 s.
- **At 50 kB/s that silence also cuts live sessions.** A new dial waits out the 10 s silence bound,
  falls through, and the fall-through closes the cached ssh connection
  (`select_dialed_ssh`, `ssh-cache-stale`). That ends every ssh session already riding it, along
  with the new dial's own failure. At 125 kB/s the measured silence (≤ 7.6 s) stays under the
  bound.

## Bounds

- **Relayed connections only,** on a relay whose `client_rx` is capped, while either seat pushes
  bulk through the same relay connection. The rig shared ONE endpoint pair. A target that is busy
  with a third peer is not measured.
- **Loopback relay:** no real RTT, no real loss. The queue depth comes from iroh's relay client
  and QUIC's congestion window, which a WAN path may change.
- **10 exchanges per case:** the maxima are thin.

## Candidate fixes (for T8 to weigh)

- **Derive N2 and N3 with the queue in view.** Measure T8.2's interactive classes with concurrent
  bulk, not only alone, and pick N2 so that interactive p99 stays under the 30 s bounds, with
  margin.
- **Bound the sender-side queue** for relayed traffic, so that latency tracks the rate:
  - a smaller relay-client send queue or socket buffer;
  - or interactive traffic prioritised over bulk on the relay path.

  Either is an iroh-level change, a security review like every re-vendor.

  > Dated note (2026-12-27): an iroh-level change is not the only way. iroh lets a connection set
  > its own receive window (`Connection::set_receive_window`, in 1.2.0 and in the 1.7.0 we ship),
  > and since a3b2ffd3 the mesh's stream and connection windows are our own constants
  > (`MESH_STREAM_WINDOW` and `MESH_CONNECTION_WINDOW`, `crates/proxenos-ipc/src/transport.rs`).
  > A smaller window on relayed connections might shorten the queue. Untested; the expected cost
  > is slower bulk on every relayed path with a long round trip.
- **Accept it as the BASIC tier's documented limit:** "bulk transfers make interactive sessions
  unusable on the basic tier". In that case the 50 kB/s row is out.

## The ruling (2026-12-27)

The operator chose the documented limit (rr-operator-3058). N2 is at least 125 kB/s, so the 50 kB/s
row is out, and T8.2 gains two cases: ssh with one bulk transfer running, and with three. The
words for users are `future/0190` §10's "Speed" line; T8 carries the rest (§The cost bound,
§Disclosure and T8.2 in `t8-free-relay-tier.md`). No place that shows those words to a user exists
yet: T8.8 and T8.9 build them.
