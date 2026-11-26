| Id | Date | Decision |
|---|---|---|
| rr-seat-refusal-p3-classes-1 | 2026-11-26 | Arbiter: iroh gives a dialer no read of the candidate addresses it was sent, so the direct-dial test reports, per dial, the dialer's candidate-frame count beside the seat's own advertised direct addresses counted by class, never an address; one uncommitted run against a seat bound to the host's interfaces, with iroh's portmapper off, adds the classes such a seat advertises. [§](#rr-seat-refusal-p3-classes-1--the-direct-dial-test-reports-address-classes-from-the-seat) |
| rr-seat-refusal-plan-4 | 2026-11-24 | Arbiter: proxenos-agora's tests take `futures-util`, already a workspace dependency, as a dev-dependency (one lock edge, no new package) for the relay prober test, whose proof adds a test-side splice; owed t8/15 is Kind hardening. [§](#rr-seat-refusal-plan-4--a-dev-dependency-edge-for-the-prober-test-t815-is-hardening) |
| rr-seat-refusal-ignore-1 | 2026-11-24 | Operator, on the arbiter's recommendation: a seat sends nothing in answer to a dial that a relay attributes to a non-member (iroh's `ignore`), rather than refusing it with a reply (`refuse`). [§](#rr-seat-refusal-ignore-1--a-relay-attributed-non-member-dial-goes-unanswered) |
| rr-874-review1-triage-1 | 2026-11-24 | Spent. Arbiter: triaged #874's first review; for the seat-side refusal's change, the refused-dial test's rewrite fails with a message saying the leak is back, never a panic on `connect`, uses `RelayAuth::NONE`, and shares the coord suite's existing relay and endpoint helpers in place of copies. |

### rr-seat-refusal-p3-classes-1 — the direct-dial test reports address classes from the seat

- **Date:** 2026-11-26
- **Decided by:** arbiter, on the builder's option
- **Status:** in force
- **Question:** The operator is to rule on the direct-dial remainder of owed t8/11 (owed t8/13) knowing which classes of address a refused direct dialer is sent. iroh 1.5.0 keeps the candidates a connection receives inside a private field, so a dialer cannot read them. How is the class measured?
- **Decision:** The committed direct-dial test prints, per dial, the dialer's ADD_ADDRESS frame count and the seat's own advertised direct addresses at that dial, counted by class, with no address printed. One measurement, never committed, runs the same refused dial against a seat bound to the host's interfaces with iroh's portmapper disabled, the rig's in-process relay only and rig keys only, with its predictions frozen first; the record states any class it could not observe.
- **Why:** the seat's advertised set is the only source of the frames a dialer counts. A mapping request to the operator's router is an act on their network, so the portmapper stays off.
- **Supersedes:** none

### rr-seat-refusal-plan-4 — a dev-dependency edge for the prober test; t8/15 is hardening

- **Date:** 2026-11-24
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The test that pins what a seat's silence does not hide (a wrong-version packet through the relay draws the seat's Version Negotiation) drives iroh-relay's raw client, whose `Sink` and `Stream` extension traits no dependency of proxenos-agora's tests provides. May the test add one? And what Kind is the prober residual, owed t8/15?
- **Decision:** `futures-util`, already registered in the workspace and already in the lock, is added to proxenos-agora's dev-dependencies only: one lock edge and no new package, named in the commit and shown by edges in the PR body. The test keeps a sibling control and gets one discrimination run with a test-side patch that sets the probe's version to 1. Owed t8/15 is Kind hardening; its Severity and Blocking are the operator's.
- **Why:** no product line controls the stateless answer, so the proof is test-side. A server answering a wrong-version packet is what QUIC asks of it, nothing shipped promised a seat is hidden from a prober, and the item asks to make the silence complete, so it is hardening rather than a defect.
- **Supersedes:** none

### rr-seat-refusal-ignore-1 — a relay-attributed non-member dial goes unanswered

- **Date:** 2026-11-24
- **Decided by:** operator, choosing the option the arbiter recommended (the builder's recommendation too, provided the dialer-side read and the timeout measurement held)
- **Status:** in force
- **Question:** The seat-side refusal of a relay-carried dial from a non-member, before the handshake (rr-t811-prehandshake-2), can either answer the dial with a refusal (`refuse`, a QUIC CONNECTION_REFUSED) or leave it unanswered (`ignore`, no packet in reply). Which does a seat do?
- **Decision:** `ignore`: the seat sends nothing in answer to that dial, and the dialer waits out its own timeout (the operator's word, paraphrased).
- **Why:** the operator gave no further reason. The arbiter's and the builder's: a refusal is a reply, so it tells a stranger who shares the seat's relay that the seat is online, and the relay then records the stranger as one the seat sent to and tells it when the seat leaves; an unanswered dial tells an ordinary dialer nothing it could not see from an offline seat.
- **Supersedes:** none
