| Id | Date | Decision |
|---|---|---|
| rr-handshake-deadline-rule-1 | 2026-11-27 | Arbiter: the inbound handshake deadline is 30 s on a stated reason, not a measurement (it equals proxenos-mesh's dial bound), with a compile-time check in proxenos-mesh if one line holds it; the pinning test fills every slot with stalled dialers and asserts only the honest dial's patience. [§](#rr-handshake-deadline-rule-1--the-handshake-deadlines-basis-and-its-test) |

### rr-handshake-deadline-rule-1 — the handshake deadline's basis and its test

- **Date:** 2026-11-27
- **Decided by:** arbiter
- **Status:** in force
- **Question:** For owed t13/108's fix, is a 30 s deadline on each inbound mesh handshake, equal to proxenos-mesh's dial bound, an acceptable basis without a measurement, and may the pinning test stall handshakes through a forwarder that passes only a dialer's first datagram?
- **Decision:** Yes to both. The constant's doc states the reason, says it is a reason and not a measurement, names the dial bound and states that the deadline bounds how long one handshake holds a slot, not how many a peer opens; proxenos-mesh holds a one-line compile-time check that its dial bound is not above it if the constant can be made public for it. The test uses the real clock and a test-only short deadline, takes its slot count from `MAX_INFLIGHT_HANDSHAKES`, and asserts one time bound, the honest dial's patience, well under the QUIC idle timeout; a rebind keeps the production value. No text describes a peer that keeps a handshake alive.
- **Why:** an honest dial under the dial bound has given up by the deadline, so the value cannot refuse one; the forwarder's peer goes silent after its first datagram, which is not a recipe.
- **Supersedes:** none
