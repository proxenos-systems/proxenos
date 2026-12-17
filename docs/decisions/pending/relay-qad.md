| Id | Date | Decision |
|---|---|---|
| rr-874-qad-carveout-1 | 2026-11-24 | Operator, in the arbiter's wording: invariants.md and the mesh rules say that a relay's QUIC address discovery listener is the one thing it answers outside its access control, that it relays nothing, and that it is not admission. [§](#rr-874-qad-carveout-1--the-normative-text-names-quic-address-discovery-as-outside-access-control) |
| rr-874-qad-carveout-2 | 2026-11-24 | Operator, in the arbiter's wording: the relay's access control gates the relay protocol only; invariants.md names the QUIC address discovery listener and the HTTP(S) listener's fixed pages (a dated reading of iroh-relay 1.4.1) and ACME answers as outside it, the BYO-relay bullet's honest limit adds QUIC address discovery, and ADR 0012 gains the same note for paid and hosted relays as for free ones. [§](#rr-874-qad-carveout-2--the-normative-text-names-what-a-relay-answers-outside-access-control) |
| rr-874-free-tier-inventory-1 | 2026-11-24 | Operator: ADR 0012's list of what a free relay sees gains its QUIC address discovery listener, in the arbiter's wording, and the free relay tier's data inventory gains a row for it in the beta-ring row's words: any prober's source IP and UDP port, returned to it, kept only for the connection's life, joinable to a device's relay connection by IP and timing. [§](#rr-874-free-tier-inventory-1--a-free-relays-quic-address-discovery-in-its-records) |
| rr-874-delta-triage-1 | 2026-11-24 | Spent. Arbiter: triaged #874's delta review: three text changes drafted for the operator, one code fix (the relay-up journal line says, when QUIC address discovery is bound, that it answers any prober, beside the access control it names), and six findings answered with no change. |
| rr-874-round1-texts-1 | 2026-11-24 | Spent. Arbiter: cleared #874's first review round's fix texts: one t8/09 sentence on what landed and what remains, the changelog split into a short Changed entry and a short Security entry, and one function for the relay-up journal line, whose commit carries `Introduced-in: #53`. |
| rr-q2-answer-1 | 2026-11-21 | Operator: a seat's address candidates reaching a non-member before the seat's admission refuses it are accepted within the existing envelope, with no ADR change and a disclosure line that names removed members, and the item is to be raised upstream with n0. [§](#rr-q2-answer-1--accept-the-candidate-exposure-with-a-disclosure-line) |
| rr-q3-row-1 | 2026-11-21 | Operator: the release-readiness data inventory gains one row for the relays' QUIC address discovery, in the existing beta-ring table, including that the relay could join the UDP port to a seat's relay connection by IP and timing. [§](#rr-q3-row-1--one-data-inventory-row-for-quic-address-discovery) |
| rr-relay-m1a-pin-1 | 2026-11-21 | Arbiter: the non-member candidate pin asserts that every refused dial ends with the admission refusal and that at least one of ten received a candidate frame, not an exact count, because the order is a race; the measured rate stays a dated fact in the test's doc. [§](#rr-relay-m1a-pin-1--the-candidate-pin-asserts-the-leak-exists-not-a-rate) |
| rr-relay-qad-client-1 | 2026-11-21 | Arbiter, kept by the operator: the relay's QUIC address discovery round-trip test uses an iroh endpoint as its client, with iroh's `unstable-net-report` and iroh-relay's `test-utils` on proxenos-agora's dev-dependencies only, the lock unchanged, and a ci.yml guard that refuses `test-utils` in the shipped graph. [§](#rr-relay-qad-client-1--the-qad-round-trip-uses-an-iroh-endpoint-and-two-dev-features) |
| rr-relay-qad-q1-1 | 2026-11-19 | Operator: the relay serves iroh's QUIC address discovery listener without admission, with a per-source limit in the relay box's firewall as the interim bound and the transport-level cap filed as owed. [§](#rr-relay-qad-q1-1--qad-without-admission-a-firewall-limit-for-now-the-cap-owed) |
| rr-relay-qad-round1-1 | 2026-11-23 | Spent. Arbiter: triaged the relay QAD lane's first local review round: two findings applied, one fixed by citing the Q1 answer by its own id, two left with their reasons, and the fixed UDP 7842 bind ruled not major, with no code change, with one README clause saying agora does not start if it cannot bind that port. |
| rr-t8-10-header-1 | 2026-11-21 | Operator: owed t8/10 is minor and not a release gate; if it is still unfixed when the release is cut, it moves to `docs/future/`. [§](#rr-t8-10-header-1--owed-t810-is-not-a-release-gate) |
| rr-t811-header-1 | 2026-11-23 | Operator, on the arbiter's recommendation: owed t8/11 is moderate and gates the release; a vendored iroh fix was to be planned and built in its own lane (the part rr-t811-prehandshake-2 replaces), the item is to be raised with n0, and the relay redeploy is not held. [§](#rr-t811-header-1--t811-gates-the-release-with-a-vendored-fix-lane) |
| rr-t811-prehandshake-2 | 2026-11-23 | Operator, on the arbiter's recommendation: owed t8/11 is to be fixed by a seat-side refusal, before the handshake, of relay-carried dials from non-members, built in proxd as its own change after the relay QAD PR; the vendored iroh fix lane is dropped, and t8/11 then narrows to the direct dial, still to be raised with n0. Arbiter: until the refusal lands t8/11 keeps its severity and release gate, with the refusal as its closing condition, and the direct-dial remainder's header is the operator's when it is filed. [§](#rr-t811-prehandshake-2--a-seat-side-refusal-before-the-handshake-replaces-the-vendored-fix) |

### rr-874-qad-carveout-2 — the normative text names what a relay answers outside access control

- **Date:** 2026-11-24
- **Decided by:** operator, approving on 2026-11-24 the wording the arbiter put to them (the builder's drafts, corrected by the arbiter)
- **Status:** in force
- **Question:** #874's delta review found that rr-874-qad-carveout-1's sentence, that QUIC address discovery is "the one thing" a relay answers outside its access control, overclaims: iroh-relay's HTTP(S) listener also completes a TLS handshake and serves fixed pages to anyone, and with a Let's Encrypt certificate it answers ACME's TLS-ALPN-01 challenge. The review also found that the BYO-relay bullet's honest limit and ADR 0012's paid and hosted relays did not name QUIC address discovery. What do those texts say instead?
- **Decision:** In the arbiter's wording, which the operator approved: invariants.md's mesh transport bullet says the access control gates the relay protocol only, and names the QUIC address discovery listener and the HTTP(S) listener's fixed pages and ACME answers as answered outside it, the pages as a dated reading of iroh-relay 1.4.1; the BYO-relay bullet's honest limit adds that with `[relay.tls]` set the relay tells any prober that prober's own address and relays nothing for it; ADR 0012 gains a note for paid and hosted relays in the free-relay line's words. rr-874-qad-carveout-1's other two insertions (QUIC address discovery is not admission, and the mesh rules' parenthesis) stand unchanged. The byzantion/10.2 close text is a closed record and is not edited.
- **Why:** the operator gave no further reason. The review's was that the normative text must not claim a single exception where iroh-relay 1.4.1 has several, and that every relay tier's record must name what its QUIC address discovery listener sees.
- **Supersedes:** rr-874-qad-carveout-1 (in part: the mesh transport bullet's sentence)

### rr-874-qad-carveout-1 — the normative text names QUIC address discovery as outside access control

- **Date:** 2026-11-24
- **Decided by:** operator, approving the arbiter's wording
- **Status:** partly superseded by rr-874-qad-carveout-2
- **Question:** #874's review found that the relay now serves QUIC address discovery outside its access control (decided in rr-relay-qad-q1-1), while invariants.md and the mesh rules say the relay has no exempt path and never record the exception. Do they gain text saying so, and in which words?
- **Decision:** Three insertions in the arbiter's wording: one in invariants.md's mesh transport bullet, one after its hosted relay's admission predicate, and one in the mesh rules' hosted relay line. The first and third say the listener answers any prober and relays nothing; the second says it is not admission and admits nobody to the relay. The operator approved all three (the operator's words, paraphrased). The byzantion/10.2 close text is a closed record and is not edited.
- **Why:** the operator gave no further reason; the arbiter's reason was that the normative text must state the one exception the Q1 answer made, so that "no exempt path" is not read as covering it.
- **Supersedes:** none

### rr-874-free-tier-inventory-1 — a free relay's QUIC address discovery in its records

- **Date:** 2026-11-24
- **Decided by:** operator; the ADR line in the arbiter's wording
- **Status:** in force
- **Question:** #874's review found that a free relay runs the same agora with `[relay.tls]`, so it serves QUIC address discovery too, while neither the free relay tier's data inventory nor ADR 0012's list of what a free relay sees names it; the beta-ring row (rr-q3-row-1) covers the managed relays only. Do those records gain it, and in which words?
- **Decision:** ADR 0012 gains one line under "What a free relay sees", in the arbiter's wording, and the free relay tier's data inventory gains one row after "Relayed datagrams", in the words of the approved beta-ring row; the operator approved both (the operator's words, paraphrased).
- **Why:** the operator gave no further reason. The review's was that a free box serves the listener too, so its records must name what it sees; the join clause is the one the operator kept in the beta-ring row.
- **Supersedes:** none

### rr-q2-answer-1 — accept the candidate exposure with a disclosure line

- **Date:** 2026-11-21
- **Decided by:** operator
- **Status:** in force
- **Question:** A seat refuses a non-member only after the handshake, and an in-process test showed the seat's address candidates usually reach the refused dialer first; once relays serve QUIC address discovery, those candidates include the seat's public address and port. Is that accepted, noted in ADR 0012, or a reason to hold the relay fix until upstream changes the order?
- **Decision:** Accepted within the existing envelope, with no ADR change and a disclosure line that names the removed-member case, and the item is to be raised with n0 among the tracked iroh upstream items (the operator's pick, paraphrased).
- **Why:** the operator judged the risk small when accepting it. That a seat announces its endpoint id on the local network by default was raised afterwards and led to rr-t811-header-1.
- **Supersedes:** none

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
- **Status:** partly superseded by rr-seat-refusal-plan-3
- **Question:** The non-member candidate test's dials were mixed (most received a candidate frame before the refusal, a few did not), so an exact count would be flaky. What does the pin assert?
- **Decision:** Every refused dial ends with the admission refusal, and at least one of ten received a candidate frame. No floor above one in ten. The measured rate is a dated fact in the test's doc, and a red on another platform is a result to report, not a fix.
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

### rr-t8-10-header-1 — owed t8/10 is not a release gate

- **Date:** 2026-11-21
- **Decided by:** operator
- **Status:** in force
- **Question:** Does the owed item about the relay's QUIC address discovery listener having no per-source connection cap gate the release?
- **Decision:** No. It is minor. If it is still unfixed when the release is cut, it moves to docs/future/.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-t811-header-1 — t8/11 gates the release with a vendored fix lane

- **Date:** 2026-11-23
- **Decided by:** operator, on the arbiter's recommendation
- **Status:** partly superseded by rr-t811-prehandshake-2
- **Question:** After the candidate exposure was accepted (rr-q2-answer-1), it was raised that a seat announces its endpoint id over mDNS on the local network by default on every platform except macOS, so more devices can hold a seat's id than first weighed. What are owed t8/11's Severity and Blocking lines, and does the relay redeploy wait for a fix?
- **Decision:** t8/11 is moderate and gates the release. A vendored iroh fix that holds a connection's candidates until the admission hook accepts it was to be planned in its own lane, with its plan to the operator first; the item is also to be raised with n0. The relay redeploy is not held by it (the operator's pick, paraphrased).
- **Why:** the arbiter recommended it once the local-network announcement widened who can hold a seat's id; the redeploy is not held because, by the operator's statement on 2026-11-23, the relays admit no mesh set up by anyone else.
- **Supersedes:** none

### rr-t811-prehandshake-2 — a seat-side refusal before the handshake replaces the vendored fix

- **Date:** 2026-11-23
- **Decided by:** operator, on the arbiter's recommendation; the arbiter for the reading named in the Decision
- **Status:** in force
- **Question:** A seat's accept loop holds each incoming connection before the handshake, and for a dial carried by a relay it can read the dialer's endpoint id there, as the relay attributes it. Is owed t8/11 fixed by refusing such dials from non-members at that point, by the vendored iroh fix rr-t811-header-1 planned, or by both?
- **Decision:** The seat-side refusal only. It is built in proxd as its own change after the relay QAD PR, with no iroh change, and the vendored iroh fix lane is dropped. t8/11 then narrows to the direct dial, which is still to be raised with n0 (the operator's pick, paraphrased). The arbiter's reading: until the refusal lands, t8/11 keeps its severity and its release gate, with the refusal as its closing condition; what the refusal leaves is filed under its own header, which is the operator's to set then.
- **Why:** the operator gave no reasons beyond the pick. The arbiter's reasons for recommending it: the refusal closes the relay-carried case, the one that made the item moderate; it avoids carrying a patched iroh across each iroh bump; and vendoring can be decided again once n0 has been asked. Its stated limits: a direct dial carries no endpoint id before the handshake and still receives the candidates, and the early id is the relay's attribution, not yet verified by TLS.
- **Supersedes:** rr-t811-header-1 (in part: the vendored iroh fix lane)
