| Id | Date | Decision |
|---|---|---|
| rr-q3-row-1 | 2026-11-21 | Operator: the release-readiness data inventory gains one row for the relays' QUIC address discovery, in the existing beta-ring table, including that the relay could join the UDP port to a seat's relay connection by IP and timing. [§](#rr-q3-row-1--one-data-inventory-row-for-quic-address-discovery) |
| rr-relay-m1a-pin-1 | 2026-11-21 | Arbiter: the non-member candidate pin asserts that every refused dial ends with the admission refusal and that at least one of ten received a candidate frame, not an exact count, because the order is a race; the measured rate stays a dated fact in the test's doc. [§](#rr-relay-m1a-pin-1--the-candidate-pin-asserts-the-leak-exists-not-a-rate) |
| rr-relay-qad-client-1 | 2026-11-21 | Arbiter, kept by the operator: the relay's QUIC address discovery round-trip test uses an iroh endpoint as its client, with iroh's `unstable-net-report` and iroh-relay's `test-utils` on proxenos-agora's dev-dependencies only, the lock unchanged, and a ci.yml guard that refuses `test-utils` in the shipped graph. [§](#rr-relay-qad-client-1--the-qad-round-trip-uses-an-iroh-endpoint-and-two-dev-features) |
| rr-relay-qad-q1-1 | 2026-11-19 | Operator: the relay serves iroh's QUIC address discovery listener without admission, with a per-source limit in the relay box's firewall as the interim bound and the transport-level cap filed as owed. [§](#rr-relay-qad-q1-1--qad-without-admission-a-firewall-limit-for-now-the-cap-owed) |
| rr-t8-10-header-1 | 2026-11-21 | Operator: owed t8/10 is minor and not a release gate; if it is still unfixed when the release is cut, it moves to `docs/future/`. |

### rr-q3-row-1 — one data inventory row for QUIC address discovery

- **Date:** 2026-11-21
- **Decided by:** operator
- **Status:** in force
- **Question:** The relay QAD plan's Q3 answer asked for one row in the relay's data inventory; which wording, and where does it go?
- **Decision:** The drafted row, plus a clause that the relay could join the UDP port to a seat's relay connection by IP and timing, in the existing table under the release-readiness PRD's beta-ring data inventory heading (the operator's pick, paraphrased).
- **Why:** the operator gave no further reason; the join clause was the arbiter's recommended addition.
- **Supersedes:** none

### rr-relay-m1a-pin-1 — the candidate pin asserts the leak exists, not a rate

- **Date:** 2026-11-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The non-member candidate test's dials were mixed (most received a candidate frame before the refusal, a few did not), so an exact count would be flaky. What does the pin assert?
- **Decision:** Every refused dial ends with the admission refusal, and at least one of ten received a candidate frame. No floor on the rate. The measured rate is a dated fact in the test's doc, and a red on another platform is a result to report, not a fix.
- **Why:** the order is a scheduling race; the pin is meant to fail when the order changes so that no candidate reaches a refused dialer, not to pin one machine's scheduler.
- **Supersedes:** none

### rr-relay-qad-q1-1 — QAD without admission, a firewall limit for now, the cap owed

- **Date:** 2026-11-19
- **Decided by:** operator
- **Status:** in force
- **Question:** iroh-relay's QUIC address discovery listener has no access hook or connection limit, so serving it puts an unauthenticated UDP listener on every managed relay, outside the relay's admission and the entitlement gate. Serve it as is, serve it with an interim bound and the cap owed, or build agora's own gated listener?
- **Decision:** Use iroh-relay's listener without admission, with a per-source limit in the relay box's firewall as the interim bound (the operator's act at the redeploy), and file the transport-level cap as an owed item (the operator's pick, paraphrased).
- **Why:** the operator gave no further reason; the plan's recommendation was that the listener answers a prober with nothing but its own address, and the firewall limit gives a per-source bound now at no code cost, with what it leaves open owed rather than conceded.
- **Supersedes:** none

### rr-relay-qad-client-1 — the QAD round trip uses an iroh endpoint and two dev features

- **Date:** 2026-11-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The relay QAD plan's round-trip test named iroh-relay's QUIC client, which needs a `noq` dev-dependency and so a lock change. How is the client built?
- **Decision:** An iroh endpoint is the client, with iroh's `unstable-net-report` and iroh-relay's `test-utils` on proxenos-agora's dev-dependencies only. The lock stays unchanged, the shipped graph is shown free of both features, and ci.yml's shipped-graph guard also refuses `test-utils`. The operator kept it.
- **Why:** both features add API only and pull no crate, so the test runs without a new edge; the guard keeps the cert-skip API out of shipped builds.
- **Supersedes:** none
