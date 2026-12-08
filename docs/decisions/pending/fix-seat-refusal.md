| Id | Date | Decision |
|---|---|---|
| rr-seat-refusal-plan-3 | 2026-11-24 | Arbiter: the relay arm of the non-member candidate test asserts that each dial is still pending at its deadline, with no connection and no answer; the direct arm keeps rr-relay-m1a-pin-1's form. [§](#rr-seat-refusal-plan-3--the-relay-arm-asserts-the-dial-goes-unanswered) |
| rr-seat-refusal-t813-2 | 2026-11-26 | Operator, choosing the options the arbiter recommended: owed t8/13, the direct-dial remainder, is Severity moderate and not a release gate, with the limit stated in the agora README and the changelog; owed t8/15, the prober residual, carries no Severity line and is not a release gate. [§](#rr-seat-refusal-t813-2--the-direct-dial-remainder-is-moderate-neither-item-gates-the-release) |
| rr-seat-refusal-loopback-1 | 2026-11-26 | Partly superseded by rr-arb152-answered-1; rr-880-record-call-1. Arbiter: the test rig's `loopback_only` seat keeps an IPv6 socket on every interface; the gap is filed as owed t8/17, Severity minor and not a release gate by default, and is not fixed in the change that found it, whose measurements were taken on the rig as it is. |
| rr-arb90-arb91-answered-1 | 2026-11-24 | Operator, on the arbiter's recommendation: the seat-side refusal leaves a relay-attributed non-member's dial unanswered (`ignore` stands); invariants.md's admission sentence gains a second clause, approved by name, saying the QUIC layer below still answers a malformed or wrong-version packet statelessly, so the silence does not hide a seat from a prober on its relay; that residual is owed t8/15, Kind hardening; the same answer also approved three texts of #874, which landed with #874. [§](#rr-arb90-arb91-answered-1--ignore-stands-and-the-prober-limit-enters-the-invariant) |
| rr-seat-refusal-invariant-1 | 2026-11-24 | Operator, approving the arbiter's wording by name: invariants.md's admission sentence gains the clause that a dial a relay attributes to a non-member goes unanswered before the handshake, that the relay's attribution can only turn a dial away and never admit one, and that the hook stays the authority. [§](#rr-seat-refusal-invariant-1--the-invariant-names-the-pre-handshake-refusal) |
| rr-seat-refusal-removed-seat-1 | 2026-11-24 | Operator: that a removed seat sees its old peers time out over a relay, rather than refuse it, is disclosed in the changelog and filed as owed t8/14, Severity minor and not a release gate, converting to a minor docs/future item if it is unfixed at the release cut. [§](#rr-seat-refusal-removed-seat-1--a-removed-seat-sees-its-peers-time-out-over-a-relay) |
| rr-seat-refusal-plan-1 | 2026-11-24 | Spent. Arbiter: the seat-side refusal's change closes owed t8/11 as Fixed, scoped in its close text to the relay-carried case, and files the direct-dial remainder in the same change with a header the operator sets; no hole-punch pin is added. |
| rr-seat-refusal-p3-classes-1 | 2026-11-26 | Arbiter: iroh gives a dialer no read of the candidate addresses it was sent, so the direct-dial test reports, per dial, the dialer's candidate-frame count beside the seat's own advertised direct addresses counted by class, never an address; one uncommitted run against a seat bound to the host's interfaces, with iroh's portmapper off, adds the classes such a seat advertises. [§](#rr-seat-refusal-p3-classes-1--the-direct-dial-test-reports-address-classes-from-the-seat) |
| rr-seat-refusal-plan-4 | 2026-11-24 | Arbiter: proxenos-agora's tests take `futures-util`, already a workspace dependency, as a dev-dependency (one lock edge, no new package) for the relay prober test, whose proof adds a test-side splice; owed t8/15 is Kind hardening. [§](#rr-seat-refusal-plan-4--a-dev-dependency-edge-for-the-prober-test-t815-is-hardening) |
| rr-seat-refusal-ignore-1 | 2026-11-24 | Operator, on the arbiter's recommendation: a seat sends nothing in answer to a dial that a relay attributes to a non-member (iroh's `ignore`), rather than refusing it with a reply (`refuse`). [§](#rr-seat-refusal-ignore-1--a-relay-attributed-non-member-dial-goes-unanswered) |
| rr-seat-refusal-owed-texts-1 | 2026-11-26 | Spent. Arbiter: owed t8/13, t8/15 and t8/17's texts are accepted, and t8/14's returns for one phrase, an absence claim that must say how it is known; each run that t8/13 or t8/15 quotes and that was never committed has its saved output held as a file in record T13u, and a number with no saved output is cut or goes to the operator. |
| rr-seat-refusal-t13u-form-1 | 2026-11-26 | Arbiter: record T13u takes T13t's two-commit form: one commit adds the close-text block, its transcripts and its fragment rows; after CI is green at that commit, a second adds the record built with that commit as its rev, its registry entry and its cited runs' verdicts. The limit of the two diagnostic runs behind owed t8/17 is stated in the record's block. [§](#rr-seat-refusal-t13u-form-1--record-t13u-takes-t13ts-two-commit-form) |
| rr-874-review1-triage-1 | 2026-11-24 | Spent. Arbiter: triaged #874's first review; for the seat-side refusal's change, the refused-dial test's rewrite uses `RelayAuth::NONE` and shares the coord suite's existing relay and endpoint helpers in place of copies. That the rewrite fails with a message saying the leak is back, never an `expect` panic on `connect`, is the builder's plan v3. |
| rr-arb152-answered-1 | 2026-11-26 | Spent. Operator: the seat-refusal docs commit is pushed unchanged, with its inexact address count kept in history, and the next commit on the same draft PR rewords owed t8/13 and t8/17 to the 30-run counts; the PR stays draft until the arbiter has read that correction. Arbiter, on that pick: the arbiter's record sentence of rr-seat-refusal-loopback-1 is amended to the 30-run counts. |
| rr-880-record-call-1 | 2026-11-26 | Spent. Arbiter: the one call on this PR's record pass: the sentences the pass contradicted or could not show are corrected in two docs commits, the texts first and the rebuilt record second; owed t8/13 says a refused direct dialer needs only an address and port; owed t8/14 is rewritten against the code; the record sentence of rr-seat-refusal-loopback-1 loses its address family and its cause. |
| rr-880-review1-triage-1 | 2026-11-26 | Spent. Arbiter: triaged this change's first review: the relay non-member test also dials as a member through the same rig, so its timeouts cannot come from a broken rig; the prober's listening fails on a broken relay connection; the address classifier sorts eight special-purpose ranges out of public; the texts name the fleet records whose evidence this change alters, state a removed seat's status in three cases, restore the direct arm's dated rate to the test's doc, tie the prober run to its build and disclose a new member's wait on a seat that has not installed it; the mesh rules headline went to the operator (rr-arb176-answered-1). |
| rr-arb176-answered-1 | 2026-11-26 | Operator, on the arbiter's recommendation: after the change's first review, a seat still leaves a dial that a relay attributes to a non-member unanswered (`ignore`), owed t8/14 stays Severity minor and not a release gate, and the mesh rules file's transport headline takes the short clause. [§](#rr-arb176-answered-1--ignore-and-t814s-grade-stand-the-mesh-headline-takes-the-short-form) |
| rr-880-landing-check-1 | 2026-11-26 | Spent. Arbiter: a splice run counts only if `git apply` reports no offset and the spliced file's sha256 equals one computed first, without git, by a strict applier of the same patch; this replaces a comparison of changed lines that depended on how a diff tool aligned them. |
| rr-880-recut-splices-2 | 2026-11-26 | Superseded by rr-880-recut-splices-4. Arbiter: a frozen splice that lands at an offset at the head under proof is re-cut there with the tool that made it, and the re-cut must equal the frozen patch on every line except the numbers in its `@@` lines. |
| rr-880-recut-splices-4 | 2026-11-26 | Spent. Arbiter: the re-cut of a frozen splice that lands at an offset is the frozen patch's own bytes with only the numbers in its `@@` lines shifted by the offset `git apply` reports, used only if a strict applier accepts it at the head and gives the same file as `git apply` of the frozen patch; this replaces the method of rr-880-recut-splices-2, under which a diff tool aligned one deletion two ways. |
| rr-880-batch-files-2 | 2026-11-26 | Spent. Arbiter: accepted by hash the re-cut tool and the batch script of the first review round's proof batch; re-cut files an earlier tool had written are moved aside before the batch, not overwritten. |
| rr-880-record-header-1 | 2026-11-26 | Spent. Arbiter: record T13u's block, whose header said that the commits after its repeat runs change no source or test file, names instead the four files outside `docs/` and `changelog.d/` that they change, and its lists of legs and gates gain the first review round's; the record is then rebuilt at the commit that makes these changes. |
| rr-880-delta1-triage-1 | 2026-11-26 | Spent. Arbiter: triaged this change's delta review: the test's address classifier counts as non-global, whole, every block the IANA special-purpose registries mark not globally reachable, erring toward non-global; the record says its repeat runs predate the relay test's member dial and counts the transcripts' shortened copies as they are; a ruling entry edited in place is restored; the transcripts' notes name a stale label in the proof batch's log and the limit of the strict applier's line split; the test's doc names the member dial; the operator's picks are rr-arb185-answered-1. |
| rr-arb185-answered-1 | 2026-11-26 | Spent. Operator, after the change's delta review: a dated note in the closed byzantion phase doc points to owed t8/14; the finding on T13t's close is declined; a new member's unanswered relay dial to a seat that has not yet installed it is filed as an owed item, Severity minor and not a release gate; one more delta review follows the fixes. |
| rr-arb186-answered-1 | 2026-11-26 | Spent. Operator, approving by name the byzantion phase doc's dated note in the arbiter's wording. |
| rr-880-delta2-triage-1 | 2026-11-27 | Spent. Arbiter: triaged this change's second delta review: the test's address classifier classes the terminated 6to4 relay anycast block whole as non-global, and its table gains a public row just outside twelve of the classifier's hand-written ranges; the texts say which classifier the repeat runs' address counts came from and that those runs predate the relay test's member dial; a ruling entry's line cite names its commit; the record counts its shortened copies as copies and names the first review round's fix commits; no further review round. |
| rr-arb197-answered-1 | 2026-11-27 | Spent. Operator, after the change's second delta review: the dated note in the closed byzantion phase doc is not changed, and a line of the same wording is added after that phase's 2.4 close; the two pushed commits are not rewritten; no further review round. |
| rr-880-final-record-call-1 | 2026-11-27 | Spent. Arbiter: the one call on this change's record pass at its declared final head: the transcripts' notes and the record describe the second delta review's splices as twelve widened hand-written ranges of the classifier and one narrowed; the strict applier's line-split list gains the carriage return; two scripts are described only as kept outside the repository; the changelog and two owed items no longer say a dialer redials at once; an owed item gives a run's date; the second delta review's rows are narrowed and marked spent. |

### rr-seat-refusal-p3-classes-1 — the direct-dial test reports address classes from the seat

- **Date:** 2026-11-26
- **Decided by:** arbiter, on the builder's option
- **Status:** partly superseded by rr-seat-refusal-loopback-1
- **Question:** The operator is to rule on the direct-dial remainder of owed t8/11 (owed t8/13) knowing which classes of address a refused direct dialer is sent. iroh 1.5.0 keeps the candidates a connection receives inside a private field, so a dialer cannot read them. How is the class measured?
- **Decision:** The committed direct-dial test prints, per dial, the dialer's ADD_ADDRESS frame count and the seat's own advertised direct addresses at that dial, counted by class, with no address printed. One measurement, never committed, runs the same refused dial against a seat bound to the host's interfaces with iroh's portmapper disabled, the rig's in-process relay only and rig keys only, with its predictions frozen first; the record states any class it could not observe.
- **Why:** the seat's advertised set is the only source of the frames a dialer counts. A mapping request to the operator's router is an act on their network, so the portmapper stays off.
- **Supersedes:** in part, the means of the second condition the arbiter set when it accepted the lane's plan v4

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

### rr-seat-refusal-t813-2 — the direct-dial remainder is moderate; neither item gates the release

- **Date:** 2026-11-26
- **Decided by:** operator, choosing the option the arbiter recommended for each of two questions
- **Status:** in force
- **Question:** After the seat-side refusal closes owed t8/11 for a relay-carried dial, what are the headers of the two items it leaves: owed t8/13 (a refused direct dialer can still be sent the seat's other addresses, public ones included, as measured on one host) and owed t8/15 (a prober on the seat's relay can still tell the seat is online)?
- **Decision:** t8/13 is Kind defect, Severity moderate, not a release gate, with the limit stated in the agora README and the changelog. t8/15 is Kind hardening with no Severity line, not a release gate, and joins the report to n0 (Severity and Blocking are the operator's picks, paraphrased; Kind is the arbiter's).
- **Why:** the operator gave no further reason. The option they chose said the dialer needs a working address of the seat first, the fix sits in iroh, and a release gate can still be set later. The same day the operator confirmed the same grade on the corrected reach: an address and port are enough, and the dialer learns the seat's endpoint id (a code read of iroh 1.5.0, not a run).
- **Supersedes:** none

### rr-arb90-arb91-answered-1 — ignore stands, and the prober limit enters the invariant

- **Date:** 2026-11-24
- **Decided by:** operator, taking the arbiter's recommended updates
- **Status:** in force
- **Question:** A measurement showed that a seat's QUIC stack still answers some crafted packets statelessly through the relay, so a seat that leaves a non-member's dial unanswered is not hidden from a deliberate prober. Does the unanswered refusal stand, does the approved invariants clause gain a sentence saying so, and is the residual filed?
- **Decision:** The unanswered refusal stands. invariants.md's admission sentence gains, after the approved clause, the words the operator approved by name: the QUIC layer below still answers a malformed or wrong-version packet statelessly, so the silence does not hide a seat from a prober on its relay. The residual is owed t8/15, Kind hardening (the operator's words, paraphrased). The same answer also approved three texts of #874, which landed with #874.
- **Why:** the operator gave no further reason. The arbiter's: a refusal would tell every dialer that the seat is online, and the silence still hides it from every ordinary dialer.
- **Supersedes:** none

### rr-seat-refusal-invariant-1 — the invariant names the pre-handshake refusal

- **Date:** 2026-11-24
- **Decided by:** operator, approving by name the wording the arbiter proposed
- **Status:** in force
- **Question:** invariants.md's mesh bullet says a non-member is rejected at `after_handshake`. With the seat now leaving a relay-attributed non-member's dial unanswered before the handshake, which words does the bullet gain?
- **Decision:** After "rejected at `after_handshake` before any application byte", the clause: a dial that a relay attributes to a non-member goes unanswered before the handshake; the relay's attribution can only turn a dial away, never admit one, and the hook stays the authority (the arbiter's wording, which the operator approved).
- **Why:** the operator gave no further reason. The arbiter's: the wording is tighter on what the attribution can do.
- **Supersedes:** none

### rr-seat-refusal-plan-3 — the relay arm asserts the dial goes unanswered

- **Date:** 2026-11-24
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Under the seat-side refusal, a relay-carried dial from a non-member gets no answer, so the non-member candidate test's relay arm can no longer require the dial to complete and then be refused. What does that arm assert, and what happens to the pin rr-relay-m1a-pin-1 set?
- **Decision:** The relay arm asserts that each of its dials is still pending at the test's deadline, with no connection and no answer, the deadline below the dialer's own idle timeout. The direct arm keeps rr-relay-m1a-pin-1's form: every refused dial ends with the admission refusal, and at least one of ten received a candidate frame.
- **Why:** the arbiter accepted the two arms' forms as ruled and gave no reason of its own; the forms' reasons are in the test's doc comment (crates/proxenos-agora/tests/coord/nonmember_candidates.rs:32-42 at 7255a5d0).
- **Supersedes:** rr-relay-m1a-pin-1 (in part)

### rr-seat-refusal-removed-seat-1 — a removed seat sees its peers time out over a relay

- **Date:** 2026-11-24
- **Decided by:** operator; the item's Kind, defect, is the arbiter's call
- **Status:** in force
- **Question:** Under the seat-side refusal, a seat removed from a mesh no longer sees its old peers refuse it over a relay; its dials time out and its mesh status shows those peers as it would offline ones. Is that disclosed, filed, or both?
- **Decision:** It is disclosed in the changelog and filed as owed t8/14, Severity minor and not a release gate; if it is unfixed at the release cut it converts to a minor docs/future item (the operator's words, paraphrased).
- **Why:** the operator gave none of their own.
- **Supersedes:** none

### rr-seat-refusal-t13u-form-1 — record T13u takes T13t's two-commit form

- **Date:** 2026-11-26
- **Decided by:** arbiter, on the builder's option
- **Status:** in force
- **Question:** A record's rev must be a commit whose tree holds the record's close-text block, and the block cites CI at the change's head before the record's commits, 5242e402. Does T13u's block, its record file and its registry entry go in one commit or two?
- **Decision:** Two, as record T13t did (rr-876-t13t-rev-1): the first commit adds the close-text block, its transcripts and its fragment rows; after CI is green at that commit, a second adds the record built with that commit as its rev, its registry entry and its cited runs' verdicts. The limit of the two diagnostic runs behind owed t8/17 (filtered output, the tree's bytes not recorded) is stated in the record's own block.
- **Why:** a record built at 5242e402 would index a block that does not exist at that rev, so the evidence check refuses it.
- **Supersedes:** none

### rr-arb176-answered-1 — ignore and t8/14's grade stand; the mesh headline takes the short form

- **Date:** 2026-11-26
- **Decided by:** operator, taking the options the arbiter recommended
- **Status:** in force
- **Question:** After this change's first review, do `ignore` and owed t8/14's grade stand? And which headline does the mesh rules file take for the new admission clause?
- **Decision:** `ignore` stays; owed t8/14 stays Severity minor and not a release gate; the mesh rules file's transport headline gains the short clause, that a dial a relay attributes to a non-member goes unanswered before the handshake.
- **Why:** the operator took the recommended options and gave no reason of their own. The arbiter's: the silence still gives an ordinary dial nothing and becomes complete if the prober residual is fixed upstream, and a removed seat should learn of its removal from a notice.
- **Supersedes:** none
