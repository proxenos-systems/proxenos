| Id | Date | Decision |
|---|---|---|
| rr-relay-m1a-pin-1 | 2026-11-21 | Arbiter: the non-member candidate pin asserts that every refused dial ends with the admission refusal and that at least one of ten received a candidate frame, not an exact count, because the order is a race; the measured rate stays a dated fact in the test's doc. [§](#rr-relay-m1a-pin-1--the-candidate-pin-asserts-the-leak-exists-not-a-rate) |
| rr-relay-qad-client-1 | 2026-11-21 | Arbiter, kept by the operator: the relay's QUIC address discovery round-trip test uses an iroh endpoint as its client, with iroh's `unstable-net-report` and iroh-relay's `test-utils` on proxenos-agora's dev-dependencies only, the lock unchanged, and a ci.yml guard that refuses `test-utils` in the shipped graph. [§](#rr-relay-qad-client-1--the-qad-round-trip-uses-an-iroh-endpoint-and-two-dev-features) |

### rr-relay-m1a-pin-1 — the candidate pin asserts the leak exists, not a rate

- **Date:** 2026-11-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The non-member candidate test's dials were mixed (most received a candidate frame before the refusal, a few did not), so an exact count would be flaky. What does the pin assert?
- **Decision:** Every refused dial ends with the admission refusal, and at least one of ten received a candidate frame. No floor on the rate. The measured rate is a dated fact in the test's doc, and a red on another platform is a result to report, not a fix.
- **Why:** the order is a scheduling race; the pin is meant to fail when the order changes so that no candidate reaches a refused dialer, not to pin one machine's scheduler.
- **Supersedes:** none

### rr-relay-qad-client-1 — the QAD round trip uses an iroh endpoint and two dev features

- **Date:** 2026-11-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The relay QAD plan's round-trip test named iroh-relay's QUIC client, which needs a `noq` dev-dependency and so a lock change. How is the client built?
- **Decision:** An iroh endpoint is the client, with iroh's `unstable-net-report` and iroh-relay's `test-utils` on proxenos-agora's dev-dependencies only. The lock stays unchanged, the shipped graph is shown free of both features, and ci.yml's shipped-graph guard also refuses `test-utils`. The operator kept it.
- **Why:** both features add API only and pull no crate, so the test runs without a new edge; the guard keeps the cert-skip API out of shipped builds.
- **Supersedes:** none
