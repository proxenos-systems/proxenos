| Id | Date | Decision |
|---|---|---|
| rr-867-outside8-1 | 2026-11-30 | Arbiter, on the relay door's eighth outside round: two of the three texts were found true and the stalled-handshake test's doc false in two timing clauses; both clauses are removed, so the doc says what every read of the share before the deadline's end must show and what the counters show, and one comment in the test is brought in line; no code changes. [§](#rr-867-outside8-1--the-eighth-outside-rounds-cuts) |
| rr-867-outside7-1 | 2026-11-30 | Arbiter, on the relay door's seventh outside round: four of the six narrowed texts were found true and two false in one ordering each; those two are cut to what holds in every case (the door's doc no longer says whose close it is or its code, and the stalled-handshake test's doc says what its assert reads), and one more comment on iroh's bind is brought in line; no code changes. [§](#rr-867-outside7-1--the-seventh-outside-rounds-cuts) |
| rr-867-outside6-1 | 2026-11-30 | Arbiter, on the relay door's sixth outside round: the round confirmed the code and found no behaviour defect; three sentences of the door's doc and README, two test comments and one doc comment are narrowed to what the code does; four points on what tests can observe are notes, with no change. [§](#rr-867-outside6-1--the-sixth-outside-rounds-text-fixes) |
| rr-867-outside5-1 | 2026-11-30 | Operator, on the arbiter's triage of the relay door's fifth outside round: a relay that has ended is no longer hidden by a stop signal arriving with it, so agora still exits with an error; the README's epoch-refusal sentence and the door's close-bound sentence are corrected; one sentence says the transport's own closes say nothing of the door's decision; a stop held by a stalled reload or an undrained standard output is a stated limit carried by owed items; five tests are tightened; a sixth outside round runs. [§](#rr-867-outside5-1--the-fifth-outside-rounds-fixes-and-limits) |
| rr-867-secreview-d1-1 | 2026-11-30 | Operator, on the arbiter's triage of the relay door's second security review: a service manager's stop runs agora's ordered shutdown, the door's endpoint close is bounded, the door takes the fewest addresses a peer may name for NAT traversal, four tests are added and several docs are corrected; a stalled event sink holding the door's accept loop is a stated limit; the rest is declined or carried by owed items. [§](#rr-867-secreview-d1-1--the-second-security-reviews-fixes-limits-and-declines) |
| rr-867-outside4-answered-1 | 2026-11-30 | Spent. Operator: answered the rest of the relay door's fourth outside round. Another holder of the transport closing or rebinding its endpoint while the door serves is a stated limit in the door's doc, not a code change. What "delivered" and "a peer sees" mean is narrowed in the door's doc (a stream the peer stopped after the write counts as delivered; a close whose frames are lost reads to the peer as an idle timeout); ADR 0028's linger bullet is unchanged. One further outside round covers only the changes since the fourth, and a security review of the changes since the first one runs before the merge. |
| rr-867-outside4-triage-1 | 2026-11-30 | Spent. Arbiter: triaged the relay door's fourth outside round in part: the read deadline is again one instant from the accept, with no deadline when that sum cannot be represented; the sentence on connections the door has not taken at its shutdown names a handshake completed before the stop too; two tests are tightened, one is added, and one test's doc names what it does not observe. The rest waits for the operator. |
| rr-867-outside3-1 | 2026-11-30 | Operator: from the relay door's third outside round, no behaviour changes: two stated limits (a relay client still registering when the relay shuts down, and a handshake completing while the door shuts down, closed with code 0), owed t9/108 widened to carry the relay library's shutdown and spawn error, two of the door's doc claims narrowed with ADR 0028's linger bullet unchanged, seven points declined, new owed t9/109 after 1.0 for the coordinator's endpoint at shutdown, and a further outside round before the merge. [§](#rr-867-outside3-1--two-stated-limits-two-narrowed-doc-claims-and-a-new-owed-item) |
| rr-867-outside3-triage-1 | 2026-11-29 | Spent. Arbiter: triaged the relay door's third outside round in part: the door's endpoint is closed, not left to a drop, when its serving ends; a read deadline near the largest duration no longer panics; two tests are tightened; three comments are corrected to what the code does. The rest waits for the operator. |
| rr-867-door-linger-1 | 2026-11-29 | Operator: the door's answer linger after a delivered answer becomes one of its bounds, 2 s by default, so the answer-deadline test can set it; ADR 0028's list of the door's numbers gains it in wording approved by name. The door has five bounds; the entry that named four stands as written. [§](#rr-867-door-linger-1--the-doors-answer-linger-is-one-of-its-bounds) |
| rr-867-owed-106-108-1 | 2026-11-29 | Operator: owed t9/106 (the event sink's writes) and owed t9/108 (the single-mesh run path's relay after its coordinator fails to start) are hardening items, each Blocking After 1.0., in wording approved by name. [§](#rr-867-owed-106-108-1--t9106-and-t9108-wait-until-after-10) |
| rr-867-outside2-1 | 2026-11-29 | Operator: four findings of the relay door's second outside round are stated limits, not code changes; one is declined as already documented; the waiting-attempt queue's numbers join owed t9/96, and moving the event sink's writes off the runtime's workers is owed. [§](#rr-867-outside2-1--four-stated-limits-and-two-owed-clauses) |
| rr-867-outside2-triage-1 | 2026-11-29 | Spent. Arbiter: triaged the relay door's second outside round: the door's answer after its linger and a handler ended by shutdown close with the refusal code, the reclaim mark is read in one hold, a failed coordinator bind shuts the relay down, the request cap's window cannot overflow, and four tests are tightened; a stalled event sink holding a successful answer was then ruled a stated limit with an owed item, on the operator's pick. |
| rr-867-round1-precheck-1 | 2026-11-29 | Spent. Arbiter: accepted the pre-check of the relay door's local review round after its second delta, with one correction; owed t13/114 says its dial-site search ran over `crates/` and names the hits outside it, the batch's head sentence names the three runs re-run at the fix commit, and no second round is run. |
| rr-867-delta2-pin-decline-1 | 2026-11-29 | Operator: the agora config test keeps its exact compare against the startup refusal's text; the second delta review's suggestion to check only that the text is contained is declined. [§](#rr-867-delta2-pin-decline-1--the-config-test-keeps-its-exact-compare) |
| rr-867-delta2-triage-1 | 2026-11-29 | Spent. Arbiter: triaged the relay door's second delta review: the deadline test cuts its forwarder once the stalled handshake starts, and a long doc line is rewrapped; the two record findings are answered by the last record rebuild, with owed t9/103 gaining its criterion bullet in the batch's close text; the hand-listed dial bounds become an owed item and the exact-compare finding is declined, each on the operator's pick; the order of the work. |
| rr-867-custody-wording-1 | 2026-11-28 | Operator: the transport-key custody passage's Windows bracket says which unix refusal its `InsecurePermissions` refusal is the same as, the mode check, since the owner refusal added beside it returns its own error. [§](#rr-867-custody-wording-1--the-windows-refusal-names-the-unix-check-it-matches) |
| rr-867-t9-103-close-1 | 2026-11-28 | Operator: owed t9/103 closes Fixed in the relay door's PR, with root not accepted as a key file's owner; the key-custody invariant names the owner in both passages, the transport key's and the capability key's, in wording approved by name. [§](#rr-867-t9-103-close-1--t9103-closed-the-owner-named-in-the-invariant) |
| rr-audit-pairing-assert-1 | 2026-11-28 | Operator: the audit test that pairs the retired payload types with the retired kinds by position also asserts each pair; the assert is added in the relay-door PR. The exact line-count assert in the SQLite log's test stays as it is. [§](#rr-audit-pairing-assert-1--the-retired-kind-test-asserts-each-pair) |
| rr-867-t9-103-plan-1 | 2026-11-28 | Operator, then arbiter: the mesh key-file owner fix (owed t9/103) rides the relay door's PR ahead of its proof batch; on Unix a mesh key file must be owned by the process's effective user, checked after its mode, and root is not also accepted. [§](#rr-867-t9-103-plan-1--a-mesh-key-file-must-be-owned-by-the-effective-user) |
| rr-867-delta1-lock-decline-1 | 2026-11-28 | Operator: the door keeps its second read under the decision lock for an offer at the installed epoch; the first delta review's suggestion to make it one earlier read is declined. [§](#rr-867-delta1-lock-decline-1--the-equal-epoch-re-check-stays) |
| rr-867-delta1-triage-1 | 2026-11-28 | Spent. Arbiter: triaged the relay door's first delta review: the door is bound before the relay and the coordinator and serves only once both are up; a test at the request cap through the door's own limits; the port-0 refusal is also made at the hosted start; a dead refusal arm goes; the record and the batch's texts follow in the next docs commit. |
| rr-door-rule6-undelivered-1 | 2026-11-27 | Operator: rule 6 of ADR 0028's door amendment gains a sentence: an answer the door could not deliver closes as the same refusal with its decision standing, so a refusal does not always mean nothing was installed. [§](#rr-door-rule6-undelivered-1--rule-6-names-the-undelivered-answer) |
| rr-door-transport-defaults-1 | 2026-11-27 | Operator: rule 5 of ADR 0028's door amendment gains a sentence saying that two transport behaviours of the QUIC library cannot be turned off at its pinned version, and an owed item records both behaviours on every endpoint. [§](#rr-door-transport-defaults-1--rule-5-names-the-librarys-two-behaviours) |
| rr-door-relay-lag-1 | 2026-11-27 | Operator: rule 3 of ADR 0028's door amendment gains a sentence on a relay that has not seen a later snapshot, and an owed item records how a revocation reaches the relay, with the direction that the phone delivers it, retries and shows whether it arrived. [§](#rr-door-relay-lag-1--rule-3-names-a-lagging-relay) |
| rr-867-round1-triage-1 | 2026-11-27 | Spent. Arbiter: triaged the relay door's first review round (an outside model's round, the PR review and a security review) into the code changes, the stated declines, the normative sentences, the owed items, the order of the work and these ledger rows. |
| rr-door-round1-picks-1 | 2026-11-27 | Operator: from the relay door's first review round, four door changes are built (the door's endpoint gets QUIC limits of its own, an answer the door could not deliver closes as a refusal, a door bind address at port 0 is refused at load, and the journal prints the cap shares and the door's counts), and nine findings are declined in code, each stated as a limit in the texts. [§](#rr-door-round1-picks-1--the-doors-changes-and-declines-from-its-first-review-round) |
| rr-arb172-answered-1 | 2026-11-26 | Operator: approved by name the reworded sentences of the relay door's invariant and ADR amendment, included the cap sentence on a share turned on by a re-read, kept the rules headline as held, and set owed t9/96 to gate nothing. [§](#rr-arb172-answered-1--the-door-texts-approved-by-name) |
| rr-arb171-answered-1 | 2026-11-26 | Operator, choosing the option the arbiter recommended: the relay door's normative texts land with their open items stated and named as owed, rather than waiting on the measurements; the door's computed default share is recorded with its basis, the text no longer says the door's numbers were measured at the build, and the coordinator's default stays off; the PR merges after its outside review round and the security review of the relay door. [§](#rr-arb171-answered-1--the-held-texts-land-with-their-open-items-named-as-owed) |
| rr-arb170-answered-1 | 2026-11-26 | Operator: the door's refusal event keeps the refused endpoint's id; the relay door's held texts are reworded to match, saying the relay's own refusal state is counts only, and that with the opt-in event file on a refusal's event names the endpoint and the slot, never an address. [§](#rr-arb170-answered-1--the-doors-refusal-event-keeps-the-endpoint) |
| rr-join-r2b-local1-triage-1 | 2026-11-26 | Spent. Arbiter: triaged the relay door branch's first local review round: the reclaim mark's fix (an intake refuses only on a slot still due for reclaim), the decode count and three doc fixes are built; the runtime-worker finding is declined there and filed as owed t9/95 for both intakes, minor and not a release gate by default; the cap's count after it is turned on is stated in code docs only; the event-record finding went to the operator (rr-arb170-answered-1). |
| rr-join-r2b-replan2-1 | 2026-11-26 | Arbiter: the relay door's branch takes main by merge commits, now and again as the cert-lapse warning, seat-refusal and stoa changes land; the record section that conflicts with main keeps both sides, the door's block in close-date order. [§](#rr-join-r2b-replan2-1--the-door-branch-takes-main-by-merge-commits) |
| rr-door-rule8-bound-1 | 2026-11-17 | Operator: the door's held memory is bounded by rebuilding its endpoint; a rebuild drains submissions in flight, each getting the one refusal; the trigger and size are proposed with measurements, and nothing is built yet. [§](#rr-door-rule8-bound-1--the-doors-memory-is-bounded-by-a-rebuild) |
| rr-door-starvation-odin-result-1 | 2026-11-17 | Arbiter: the odin starvation run stays INCONCLUSIVE in the record, as its frozen reading says; no re-run that night, and the next run changes the instrument. [§](#rr-door-starvation-odin-result-1--the-odin-starvation-run-stays-inconclusive) |
| rr-iroh-0121-update-1 | 2026-11-17 | Operator: the upstream iroh note gains a third part for a refused remote that stays registered, stated as located but not yet attributed, cross-linked with the relay item. [§](#rr-iroh-0121-update-1--the-iroh-note-gains-a-third-part) |
| rr-relay-box-memory-1 | 2026-11-17 | Operator: the relay boxes have no memory limit with automatic restart, as far as the operator knows; a box-level ceiling with restart belongs in the relay memory item, and setting anything on a box stays the operator's act. [§](#rr-relay-box-memory-1--the-relay-boxes-memory-backstop) |
| rr-t9-66-gate-1 | 2026-11-17 | Operator: owed t9/66, the coordinator's held state for refused strangers, blocks the release (Gate RELEASE). [§](#rr-t9-66-gate-1--t966-blocks-the-release) |
| rr-door-proof-batch-1 | 2026-11-17 | Arbiter, provisional pending the review rounds: the relay door's proof batch is accepted, with no survivor and no re-run; its two misses are prediction misses, cited in the close. [§](#rr-door-proof-batch-1--the-relay-doors-proof-batch-accepted) |
| rr-door-cap-split-plan-1 | 2026-11-17 | Arbiter, provisional pending the review round: the cap split is built as planned, with the coordinator key's absent value held as a named placeholder and no merge clear until the operator's pick is recorded and built. [§](#rr-door-cap-split-plan-1--the-cap-split-built-as-planned) |
| rr-door-starvation-odin-1 | 2026-11-17 | Operator: the conclusive run of owed t9/43's starvation measurement may go on odin, contained as the build's earlier odin measurement runs were, its driver script to the arbiter by hash first. [§](#rr-door-starvation-odin-1--the-conclusive-starvation-run-may-go-on-odin) |
| rr-door-cap-default-1 | 2026-11-17 | Operator: the door's per-source count is on by default at 4; an absent key means 4. [§](#rr-door-cap-default-1--the-doors-count-is-on-at-4-by-default) |
| rr-door-cap-split-1 | 2026-11-17 | Operator: the door and the coordinator endpoint each count a source's live connections separately, under two keys that replace the one. [§](#rr-door-cap-split-1--the-door-and-the-coordinator-count-a-source-separately) |
| rr-door-already-current-1 | 2026-11-17 | Operator: the door emits a third event, `door_already_current`, at `debug` and in the opt-in sink, naming the submitter's endpoint and the slot. [§](#rr-door-already-current-1--a-third-door-event-for-already-current) |
| rr-door-reclaim-1 | 2026-11-17 | Arbiter, provisional pending the review rounds: owed t9/47's reclaim bound is a prune-pending mark, N = 2 ticks, never waiting under the registry lock; it fails closed, refusing only intakes on a slot already due for reclaim. [§](#rr-door-reclaim-1--the-reclaim-bound-is-a-prune-pending-mark) |
| rr-door-cap-reread-1 | 2026-11-17 | Operator: the relay re-reads the per-source cap's setting on SIGUSR1, which touches nothing else; SIGHUP keeps its meaning. [§](#rr-door-cap-reread-1--the-cap-is-re-read-on-sigusr1) |
| rr-door-events-1 | 2026-11-17 | Operator: the snapshot door's two event names are `door_installed` and `door_refused`, at `debug`, and a door install's source value is `door`. [§](#rr-door-events-1--the-doors-event-names-and-source-value) |
| rr-door-wire-1 | 2026-11-17 | Operator: the snapshot door's wire format, as the build proposed it, is permanent once a released seat speaks it; any change is a new protocol name. [§](#rr-door-wire-1--the-doors-wire-format) |
| rr-door-cap-shared-1 | 2026-11-17 | Operator: machines behind one address share the per-source allowance, and the relay operator's documentation says so. [§](#rr-door-cap-shared-1--machines-behind-one-address-share-the-allowance) |
| rr-door-debug-defer-1 | 2026-11-17 | Operator: the door's debug lines name the endpoint and the slot only; the source address on them, where they go, the switch and their retention are deferred to owed t9/53. [§](#rr-door-debug-defer-1--debug-lines-name-the-endpoint-and-the-slot-only) |
| rr-door-cap-setting-1 | 2026-11-17 | Operator: the per-source cap is a relay setting of its own, separate from the door's table, with its own off, changeable without a new build. [§](#rr-door-cap-setting-1--the-per-source-cap-is-its-own-relay-setting) |
| rr-door-approve-1 | 2026-11-17 | Operator: the join ceremony's relay door (plan 2) is approved as behaviour in form 2b, the door under its own key. [§](#rr-door-approve-1--the-relay-door-approved-as-behaviour-form-2b) |



### rr-867-outside8-1 — the eighth outside round's cuts

- **Date:** 2026-11-30
- **Decided by:** arbiter, the plain fix in wording it dictated
- **Status:** in force
- **Question:** The relay door's eighth outside round asked of each of the three texts the seventh round changed whether it is true in every case the code allows. It found the door's sentence and the comment on iroh's bind true, and the stalled-handshake test's doc false in two timing clauses: it said the share is read at the stall's start and every 25 ms or more after, but the test's first two reads have no sleep between them; and it said at least 2 s have passed when the waiting loop exits, but the clock is read later, in the assert. Its clauses on the counters and on a failure hold. Which are changed?
- **Decision:** Both timing clauses are removed, text only: the doc says that every read the test makes of the share, until it reads a handshake as ended by the deadline, must read the share as held, and what the test-only counters show; the list's exception becomes a release after the last of those reads. The comment above the test's loop says it samples once per pass, not every 25 ms. The 2 s assert, its message and the 3 s deadline are not changed.
- **Why:** The doc no longer says when a read happens or how much time has passed, which is what each of the last rounds found a case in; the counters and the reads it names are what the test's assertions check.
- **Supersedes:** rr-867-outside7-1 (in part: the stalled-handshake test's doc)

### rr-867-outside7-1 — the seventh outside round's cuts

- **Date:** 2026-11-30
- **Decided by:** arbiter, the plain fixes in wording it dictated
- **Status:** in force
- **Question:** The relay door's seventh outside round asked of each of the six texts the sixth round narrowed whether it is true in every case the code allows. It found four true and two false in one ordering each: the door's doc said the close of a connection whose handshake the transport's deadline ends is the transport's, code 0 or a transport error, but a peer that closes such a connection first owns its close, with its own code; and the stalled-handshake test's doc said the test cannot pass with a deadline that ends the handshake under 2 s after the stall was seen, but the test reads that end only when it next samples, so one ended just under 2 s can be read just over. A comment in the transport's bind said iroh's IPv6 socket stays bound. Which are changed?
- **Decision:** The two texts are cut to what holds in every case, text only: the door's doc says only that such a close says nothing of the door's decision, not whose close it is or its code; the test's doc says that when the loop waiting for the end exits, at least 2 s must have passed since the stall was seen, and the early-deadline item leaves its list. The test's 2 s floor, its sampling and its assert message are not changed. The bind comment says iroh's IPv6 `[::]` bind is left as it is.
- **Why:** Each of the last rounds found a case in the previous round's new words; removing a claim the code does not need ends that, where narrowing it again would not. A timestamp in the test's counters would let its doc claim more, but it is code, and the claim is not needed.
- **Supersedes:** rr-867-outside6-1 (in part: the door doc's sentence and the stalled-handshake test's doc)

### rr-867-outside6-1 — the sixth outside round's text fixes

- **Date:** 2026-11-30
- **Decided by:** arbiter, the plain fixes in wording it dictated; the notes told to the operator
- **Status:** in force
- **Question:** The relay door's sixth outside round, over the fifth round's fix, confirmed the code and found three sentences that claim more than the code does: the door's doc puts every close made before a handler holds a connection with the transport's, but the door's own over-bound refusal is one, with the refusal code; the README says an early epoch refusal logs no warning, but a failing event sink warns; and it says a refusal at the gate's final check comes after the candidate's certificates verified, but the certificate pass drops a certificate that fails and goes on. Two test comments also claim more: the stalled-handshake test is said to fail an early deadline, but it checks only 2 s of 3 s; and two comments say iroh's IPv6 socket is bound, but iroh lets that bind fail. Four points say what tests cannot observe. Which are changed?
- **Decision:** The three sentences and the three comments are narrowed, text only: the door's doc names a handshake the transport's deadline ends before the door takes it; the README says the early refusal logs no `snapshot_rollback_refused` line, and that the final check comes after the candidate's certificate pass; the test's doc names a deadline under 2 s after the stall was seen, and the 2 s floor stays; the two comments say iroh's `[::]` bind is left as it is. The four points are notes, with no change: the run-loop order test compares source positions, not the relay arm's guard; the seat test's rig binds on loopback only while the daemon does not, and the cap is off either way; the equal-epoch test observes the refusal, not that the certificate pass never started; and the linger test cannot tell the stop's close from the linger's own, which is the same close.
- **Why:** Each narrowed text claimed a case the code does not have; narrowing it is the least change that makes it true. The notes name no false claim, and each test still pins what its comment says.
- **Supersedes:** none

### rr-867-outside5-1 — the fifth outside round's fixes and limits

- **Date:** 2026-11-30
- **Decided by:** operator, choosing the option recommended to them for each; the plain fixes by the arbiter, told to the operator
- **Status:** in force
- **Question:** The relay door's fifth outside round left these open: a stop signal arriving with a relay that has already ended hides the end, so agora exits as if all were well; a stop signal sent while a reload's file read is stalled waits for the read; a standard output nobody drains holds a handler, and with it the stop; the close bound's sentence claims a little more than its timer does; a handshake the transport's deadline ends, and a peer that breaks the transport's rules, are closed by the transport, which the door's doc does not say; the README promises a warning for every epoch refusal; and several tests pass with part of what they claim broken. Which are changed, and does a further outside round run?
- **Decision:** In both of agora's modes a relay that has ended is seen before a stop signal ready at the same time, so agora exits with an error after its stop; a test pins the order. A stop held by a stalled reload read, and a handler held by an undrained standard output, are stated limits: a clause in the run loops' comments, and sentences in owed t9/108 and t9/106. One sentence in the door's doc says that a close the transport makes before a handler holds a connection, or for a peer that breaks its rules, says nothing of the door's decision. The README says which epoch refusals log the warning, and no warning is added. The close bound's sentence says what its timer ends. Four more tests are tightened: the stalled-handshake test's timing, the seat's cap read directly, the equal-epoch test's order against the certificate pass, and the linger shutdown test's hold before the stop; two test comments are corrected. A sixth outside round runs over this fix only.
- **Why:** The operator gave no reason of their own. The reasons shown with the recommended options: the failure exit chosen earlier for a relay that ends on its own should hold whatever arrives with it; the reload's file and the standard output are the relay operator's own, and a service manager's stop timeout ends the process; neither transport close is a door decision and neither contradicts the invariants; a warning at the early refusals would let any voucher holder write warning lines at will.
- **Supersedes:** none

### rr-867-secreview-d1-1 — the second security review's fixes, limits and declines

- **Date:** 2026-11-30
- **Decided by:** operator, choosing the option recommended to them for each; the plain fixes by the arbiter, told to the operator
- **Status:** in force
- **Question:** A security review of the relay door's changes since its first one, before the merge, left these open: agora stops in order only on an interrupt, not on a service manager's stop; the door waits for its endpoint's close with no bound; the door keeps the library's default for the addresses a peer may name for NAT traversal; a stalled event sink on an over-bound refusal holds the door's accept loop; seven test gaps; and several doc and text claims. Which are changed?
- **Decision:** A service manager's stop runs the same ordered shutdown as an interrupt, in both of agora's modes, and lands with a bound on the door's endpoint close, a provisional figure the library's own comment gives, unmeasured (owed t9/96 names it). The door takes the fewest NAT-traversal addresses the library allows. Four tests are added: the hosted stop's order, a handler ended in the answer's linger, an offer at the installed epoch in other bytes, and a seat's endpoint with the cap off. The stalled sink on an over-bound refusal is a stated limit in the door's doc and the README, carried by owed t9/106. Three test gaps are not pinned; two code changes are declined and named in owed t9/96 and t9/66; two hardenings of the event sink and the journal are text in owed t9/106 and t9/104. The doc fixes: the key texts name the owner rule; the door's port is not yet recorded; every refusal after the handshake is the refusal code; the README names the store's two lines a door intake logs and what the bind address tells a peer. Owed t9/109's two sentences and the door doc's sentence on a lost close are corrected in wording the operator approved by name.
- **Why:** The operator gave no reason of their own. The reasons shown with the recommended options: the stop's work only runs if the stop reaches it, and a reachable stop must end within a bound; the door gains nothing from more traversal addresses; the stalled sink's root cause is t9/106's writer, and each code option either moves the stall or changes the event contract; the declined tests are pinned a layer down, cannot be built against the real serve, or are owed already; the declined code changes contradict a ruled behaviour or guard a path no production caller takes.
- **Supersedes:** none

### rr-867-outside3-1 — two stated limits, two narrowed doc claims and a new owed item

- **Date:** 2026-11-30
- **Decided by:** operator, choosing the option recommended to them for each
- **Status:** in force
- **Question:** The relay door's third outside round left these open: the relay library's shutdown can miss a client still registering, and its spawn error drains nothing, so is the coordinator bound before the relay starts; the door's doc calls an answer handed to QUIC "delivered", and says a peer sees the answer byte then the refusal code, which does not hold for a submitter that closes first; seven points on tests and arithmetic; the coordinator's endpoint, which is dropped at shutdown without a close, outside this PR's lane; a handshake that completes while the door shuts down, which the endpoint's close ends with code 0; and whether a further outside round runs. Which are changed?
- **Decision:** No behaviour changes. The relay library's shutdown and spawn error are a stated limit, in a comment on the hosted start's bind error, and owed t9/108 is widened to carry them; the start-up order stays. The door's doc defines "delivered" as written and the stream finished, not known received; says the answer deadline bounds the wait, not the write; and says a submitter that closes first sees its own close. ADR 0028's linger bullet stays as written. A handshake that completes after the door stops accepting is closed by the endpoint with code 0 and no answer byte, stated in one sentence of the door's serve doc. Seven points are declined: the timer's rounding within a millisecond of the platform's largest instant; the window's overflow arithmetic, kept as earlier ruled; the transport's test at the largest request cap; the reclaim test's patience; a clamped linger the linger test would not catch; the answer-deadline test's bound; and the order of a permit's release and a close, which no text claims. Closing the coordinator's endpoint at shutdown is new owed t9/109, hardening, after 1.0. A fourth outside round runs after the push, and the merge waits for it.
- **Why:** The operator gave no reason of their own. The reasons shown with the recommended options: the reorder would cover only the bind error, rested on a reading, and the only caller exits its process; the spawn error is inside the relay library; the doc claims are narrowed to what the door can know; the declined points are library internals, arithmetic already ruled, or bounds that earlier rulings chose; the coordinator's endpoint is main's code, wider than this PR; and the shutdown's code 0 comes earlier than the timeout it replaces, while draining those connections would need new seams in two crates.
- **Supersedes:** none

### rr-867-door-linger-1 — the door's answer linger is one of its bounds

- **Date:** 2026-11-29
- **Decided by:** operator
- **Status:** in force
- **Question:** The relay door's local review round after its second outside round found that the answer-deadline test splits one fixed budget between a correct door's room under a loaded scheduler and the room to catch a door that lingers on an undelivered answer: the linger after a delivered answer was a private 2 s constant, so no change to the test's numbers could widen one side without narrowing the other. Does the linger become a setting the test can change, or does the test stay as it is with its limit stated?
- **Decision:** The linger becomes a field of the door's bounds, 2 s by default, so a relay's behaviour does not change, and the answer-deadline test sets it far past its wait. ADR 0028's list of the door's numbers gains the linger, in wording the operator approved by name. The door now has five bounds; the earlier entry that names owed t9/96 as covering four stands as written, and t9/96 says five.
- **Why:** The operator gave no reason of their own. With the linger set long, neither a correct door nor a lingering one depends on scheduler timing in that test.
- **Supersedes:** none

### rr-867-owed-106-108-1 — t9/106 and t9/108 wait until after 1.0

- **Date:** 2026-11-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Moving the opt-in event sink's writes off the runtime's workers is owed under rr-867-outside2-1. The same round's fix shut the hosted relay down when its coordinator fails to start, and left the single-mesh run path, which also starts its relay first, returning on that failure with its relay still serving. What are the two items' kinds and Blocking lines?
- **Decision:** Both are owed hardening items, t9/106 for the event sink and t9/108 for the single-mesh run path, each with the Blocking line "After 1.0.", in wording the operator approved by name.
- **Why:** The operator gave no reason of their own.
- **Supersedes:** none


### rr-867-outside2-1 — four stated limits and two owed clauses

- **Date:** 2026-11-29
- **Decided by:** operator, choosing the option recommended to them for each
- **Status:** in force
- **Question:** The relay door's second outside round found, among others: a request complete just after the read deadline is still served; a closed connection's share is freed one task wake after the close, so an attempt in that wake is refused; the public bind takes port 0; the key file's checks and its read open it separately; the endpoint's queue of waiting attempts is larger than the door's stated bound; and a stalled opt-in event sink can hold a successful answer before it is sent. Which are changed in code?
- **Decision:** None of these is changed in code. The read deadline bounds the wait, the close's release runs on a task the close wakes, and port 0 is the caller's to refuse: each is a stated limit, one doc sentence each. The key file's check-then-read is declined as already documented, with no owed item. The door's doc names the waiting-attempt queue and the library's defaults, and owed t9/96 gains them, unmeasured. The event sink's limit is widened to successful answers in the door's doc, and moving the sink's writes off the runtime's workers is a new owed item, after 1.0.
- **Why:** The operator gave no reason of their own. The reasons shown with the recommended options: no invariant rests on a hard read cutoff; the late release fails closed and the peer can retry; the configuration path already refuses port 0; the key file's shape is documented since main and needs write access to the key's directory; the library version exposes no setting for the queue; and for the event sink, an off-worker write would answer it for every event, so it is owed rather than patched at one site.
- **Supersedes:** none

### rr-867-delta2-pin-decline-1 — the config test keeps its exact compare

- **Date:** 2026-11-29
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** The relay door's second delta review found that a test in the agora config compares the refusal it builds byte for byte with the error the startup returns, so a reordering that put another failing check first would fail the test, and suggested checking only that the error contains the refusal. Is the compare loosened?
- **Decision:** No. The exact compare stays.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: the exact compare is deliberate; it also shows that a configuration with no file gets the refusal without a file-name prefix, which a contains check would not; and a failure prints both strings.
- **Supersedes:** none

### rr-867-custody-wording-1 — the Windows refusal names the unix check it matches

- **Date:** 2026-11-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The key-custody invariant's transport-key passage now names the owner refusal on unix, and its Windows bracket says the Windows check gives the same `InsecurePermissions` refusal. The owner refusal returns its own error. Does the bracket say which unix refusal it means?
- **Decision:** Yes. The Windows bracket says which unix refusal its `InsecurePermissions` refusal is the same as: the mode check.
- **Why:** The owner refusal added beside the bracket returns its own error, so the bracket could be read as covering it.
- **Supersedes:** none

### rr-867-t9-103-close-1 — t9/103 closed, the owner named in the invariant

- **Date:** 2026-11-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The relay door's PR fixes owed t9/103: on Unix the shared key-file loader also refuses a key file whose owner is not the process's effective user. Does the item close in this PR, and does the key-custody invariant name the owner?
- **Decision:** Owed t9/103 closes Fixed in the relay door's PR, with root not accepted as a key file's owner. The key-custody invariant names the owner in both of its passages, the transport key's and the capability key's, in wording the operator approved by name.
- **Why:** The item states that the loader read only a key file's mode, so a key file with mode 0600 owned by another user passed the check.
- **Supersedes:** none

### rr-audit-pairing-assert-1 — the retired-kind test asserts each pair

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** The audit test that scans for the retired payload types pairs each type with its retired kind by position, and asserts only that the two lists have the same length. Does it also assert each pair, and does the exact line-count assert in the SQLite log's test change?
- **Decision:** The audit test that pairs the retired payload types with the retired kinds by position also asserts each pair; the assert is added in the relay-door PR. The exact line-count assert in the SQLite log's test stays as it is.
- **Why:** The operator picked the recommended option and gave no reason of their own.
- **Supersedes:** none

### rr-867-t9-103-plan-1 — a mesh key file must be owned by the effective user

- **Date:** 2026-11-28
- **Decided by:** operator, that the fix rides this PR ahead of its proof batch; arbiter, the fix's shape, provisional pending the review
- **Status:** in force
- **Question:** Owed t9/103 found that the shared mesh key-file loader checks a key file's mode but not its owner. Does its fix ride this PR, and which owner does the check accept?
- **Decision:** The fix rides this PR as one commit, before the proof batch runs. On Unix a key file must be owned by the process's effective user, checked after the mode; root is not also accepted. The Windows check, which reads the file's access list, is unchanged.
- **Why:** The relay door's and the coordinator's keys load through this loader, so a later change there would sit under the batch's tests. Root is not also accepted because a root process's own key files pass anyway, and a non-root process can read a root-owned key whose mode has no group or world bits only through a grant beyond its mode, which is what the check refuses.
- **Supersedes:** none

### rr-867-delta1-lock-decline-1 — the equal-epoch re-check stays

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** The relay door's first delta review found that the door takes the slot's decision lock twice for an offer at the installed epoch (its step 5, then again at step 7) and suggested one earlier read of the epoch and the decision. Is it made one read?
- **Decision:** No. The second read stays. Another member's offer of the same bytes can be installed between step 5 and step 7, and step 7 comes after step 6's signature check on purpose, so one earlier read would be stale.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: the second read is the first round's fix for a race, and it sits after the signature check on purpose.
- **Supersedes:** none

### rr-door-rule6-undelivered-1 — rule 6 names the undelivered answer

- **Date:** 2026-11-27
- **Decided by:** operator, choosing the option recommended to them, which approves the sentence by name
- **Status:** in force
- **Question:** The door now closes an answer it could not deliver within its deadline as the one refusal, with the decision still counted (rr-door-round1-picks-1). Rule 6 listed the refusal's causes as failures only. Does it say so?
- **Decision:** Rule 6 gains one sentence, after its list of causes: "An answer the submitter does not take within the answer's deadline closes as the same refusal, and the decision behind it stands: a refusal does not always mean nothing was installed." Nothing else in rule 6 changes.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: the built pick made the list of causes incomplete, and a submitter could read the refusal as proof that nothing was installed.
- **Supersedes:** none

### rr-door-transport-defaults-1 — rule 5 names the library's two behaviours

- **Date:** 2026-11-27
- **Decided by:** operator, choosing the option recommended to them, which approves the sentence by name
- **Status:** in force
- **Question:** The security review found two transport behaviours of the QUIC library that the door cannot turn off at the pinned version. Rule 5 says what the door never does. Does it say these exist?
- **Decision:** Rule 5 gains a sentence: the rule is about the door's own code, and at the pinned version of the library a peer that completed the handshake can make the endpoint send path probes to addresses it names, and is told the machine's interface addresses. Owed t9/100 records both behaviours on every endpoint, with the options. It does not block a relay running the door for testing; its Blocking for the public store release is set once the fix is sized.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: the rule as written could be read as a property of the endpoint; the library's behaviours are outside the door's code and have no off switch at the pinned version.
- **Supersedes:** none

### rr-door-relay-lag-1 — rule 3 names a lagging relay

- **Date:** 2026-11-27
- **Decided by:** operator, approving the recommended sentence by name; the direction and what the item does not block are the operator's own
- **Status:** in force
- **Question:** A relay that has not seen a later snapshot cannot tell an endpoint a snapshot adds from one a later snapshot revokes. Does rule 3 say so, and what is owed for the revocation's delivery?
- **Decision:** Rule 3 gains a sentence: such an endpoint can bring the relay forward to the snapshot that names it, and that relay admits it until a current member's snapshot arrives, which evicts it and raises the floor against a repeat; seats refuse it throughout. Owed t9/99 records today's delivery (a person carries the file to a seat, and nothing confirms it) and the direction: the phone itself delivers the snapshot to the relay, retries, and shows pending, delivered or not delivered. It blocks the public store release, settled by then (built, or accepted with the limit stated to users), and not a relay running the door for testing.
- **Why:** The operator's own points: delivering the revocation to the relay reliably is the critical piece, the phone delivers it, and the item does not block a relay running the door for testing. For the rest they picked the recommended options and gave no reason of their own. The reason shown with them: every form of the delivery changes the root app's egress rule and who the door accepts, so the item is sized, not designed.
- **Supersedes:** none

### rr-door-round1-picks-1 — the door's changes and declines from its first review round

- **Date:** 2026-11-27
- **Decided by:** operator, choosing the options recommended to them
- **Status:** in force for the four changes, which bind the door's wire and its config
- **Question:** The relay door's first review round (an outside model's round, the PR review and a security review) returned findings whose fix changes what a peer or an operator sees, or that would be declined. Which are built, and which are declined and stated?
- **Decision:** Four changes are built. The door's endpoint gets QUIC limits of its own: receive windows just above the request cap, one bidirectional stream, no unidirectional stream and the smallest datagram buffer, so one connection cannot buffer far beyond the cap. An answer the door could not deliver within its deadline closes as a refusal, the decision still counted. A door bind address at port 0 is refused at load. The journal prints both cap shares and the door's three counts. Nine findings are declined in code, and the texts state each as a limit:
  - the two-tick reclaim bound holds when each decision in flight ends within a tick;
  - a stalled opt-in event sink can hold a door permit;
  - a dropped accept leaves an in-flight handshake's source charged until accept is polled again or the transport drops;
  - the root's signature is verified twice for each newer submission;
  - a root-signed snapshot has byte variants, and the first installed wins (pre-existing; a low owed item);
  - installs can delay the prune tick (pre-existing; a low owed item);
  - a retry on a capped coordinator can strand an attempt (a note in owed t9/43);
  - a connection that moves to a new address keeps charging the one that admitted it (not verified);
  - a re-read that races an in-place write of the config applies the file as it reads, if it parses.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: the four changes close a stranger's buffering, a third observable outcome, a start-up on a port no machine can dial, and a reload an operator cannot see.
- **Supersedes:** none

### rr-arb172-answered-1 — the door texts approved by name

- **Date:** 2026-11-26
- **Decided by:** operator
- **Status:** in force
- **Question:** The relay door's held texts are put to the operator by name: the reworded sentences of the invariants entry and of ADR 0028's door amendment, an optional sentence on a cap turned on by a re-read, an optional change to the mesh rules headline, and owed t9/96's gate.
- **Decision:** The reworded sentences are approved by name as shown. The cap sentence is included in rule 7. The rules headline is kept as held. Owed t9/96 gates nothing. This answer is not a word to push.
- **Why:** The operator picked the recommended option for three of the four and gave no reason of their own for any.
- **Supersedes:** none

### rr-arb171-answered-1 — the held texts land with their open items named as owed

- **Date:** 2026-11-26
- **Decided by:** operator, choosing the option the arbiter recommended
- **Status:** in force
- **Question:** The relay door's held texts still have open items: the debug lines' route and retention, the held-memory bound, the coordinator's default, and numbers that were not measured. Do they wait for the measurements or land as they stand, and when does the PR merge?
- **Decision:** They land with each open item stated and naming the owed item that closes it, rather than waiting on the measurements. The door's default share of 4 is recorded with its computed basis. The text no longer says the door's numbers were measured at the build. The coordinator's default stays off. The PR merges after its outside review round and the security review of the relay door. The option named two new owed items gating the door's being turned on at a relay. The arbiter then found both steps already owed under t9/66 and t9/43, which gate the release, filed no new item for them, and told the operator. One new item, t9/96, covers the door's four bounds. No fleet run is authorized by this answer, and no text is approved by name by it.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: the door serves nowhere yet, so what the measurements guard starts when a relay turns it on.
- **Supersedes:** none

### rr-arb170-answered-1 — the door's refusal event keeps the endpoint

- **Date:** 2026-11-26
- **Decided by:** operator, choosing the option the arbiter recommended
- **Status:** in force
- **Question:** The door's refusal event names the refused endpoint and the slot in the opt-in event file. The held texts say the relay keeps refusals as counts only. Does the event change, or do the texts?
- **Decision:** The event is unchanged. The held texts are reworded: the relay's own refusal state is counts only, and with the opt-in event file on, a refusal's event names the endpoint and the slot, never an address. The exact wording goes to the operator by name with the other held texts.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reasons shown with it: the event file is off unless a relay's config names a path; it already names endpoint ids in its allow, deny and disconnect events; a relay that must retain nothing leaves it off; and dropping the id is a code change that re-derives three proofs.
- **Supersedes:** none

### rr-join-r2b-replan2-1 — the door branch takes main by merge commits

- **Date:** 2026-11-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The relay door's branch is behind main, and three open changes (the relay certificate-lapse warning, seat-refusal and stoa) touch the same files. How does the branch take them, and how is the one conflict in the release-readiness close texts resolved?
- **Decision:** By merge commits, not a rebase: main first, then main again after each of the three lands, the certificate-lapse warning first. The close-text conflict keeps both sides whole, with the door's block placed by its close date among the others.
- **Why:** A merge keeps the pushed history, which is never rewritten, and the close texts already run by date.
- **Supersedes:** none

### rr-door-rule8-bound-1 — the door's memory is bounded by a rebuild

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** The door's transport holds state for every refused handshake from a new key, and a rebuild of its endpoint frees it. Bound it, or accept the growth as a residual cleared by a restart?
- **Decision:** Bound it by rebuilding the door's endpoint. A rebuild drains the submissions in flight, each getting the one refusal. The build proposes the trigger and the size with measurements; nothing is built yet.
- **Why:** A rebuild was measured to free all of the door's held state, so a bound is available without a restart of the relay.
- **Supersedes:** none

### rr-door-starvation-odin-result-1 — the odin starvation run stays inconclusive

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The coordinator starvation run on odin failed its own validity step (the cap-off arm made 24 member attempts where its reading required 80). Re-read it, re-run it, or record it?
- **Decision:** Record it INCONCLUSIVE, with its raw figures and the build's stated miss. A frozen reading is never re-cut after a result, and by the same thresholds the cap-off arm did not reach "reproduced" either. No re-run that night. The next run changes the instrument (the member dials on a fixed cadence and validity goes by each arm's duration), and its reading, written first, states that its thresholds were set knowing these figures.
- **Why:** A reading changed after the numbers would be fitted to them.
- **Supersedes:** none

### rr-iroh-0121-update-1 — the iroh note gains a third part

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** The held state for refused strangers sits in iroh. Where is the upstream side tracked?
- **Decision:** In the existing upstream iroh note (one conversation with the upstream maintainers), as a third part: a remote is registered before the after-handshake hook, the id map has no removal, pruning inactive endpoints is a commented-out TODO, and the measured bytes per refused key. It is stated as located, not yet attributed, and cross-linked with the relay item.
- **Why:** One note keeps every upstream ask in one conversation.
- **Supersedes:** none

### rr-relay-box-memory-1 — the relay boxes' memory backstop

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** What stops a relay box when its memory grows?
- **Decision:** As far as the operator knows, nothing but the hosting provider's defaults: there is no memory limit with automatic restart, and an out-of-memory crash or a reboot is the only backstop. A box-level ceiling with restart belongs in the relay memory item's scope. Setting anything on a relay box stays the operator's own act; the build only records it.
- **Why:** The item's fix must account for what happens on a box today.
- **Supersedes:** none

### rr-t9-66-gate-1 — t9/66 blocks the release

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** Which gate does owed t9/66 (a hosted relay's coordinator holds state for every stranger it refuses) block?
- **Decision:** Gate RELEASE.
- **Why:** The growth affects every hosted relay running today, and a per-address count does not bound it.
- **Supersedes:** none

### rr-door-proof-batch-1 — the relay door's proof batch, accepted

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** provisional, pending the review rounds
- **Question:** The proof batch at the cap split's head caught every splice; the checker read two differences. Is it accepted?
- **Decision:** Accepted, with no survivor and no re-run. The arbiter re-applied every splice at the head by script with no mismatch. The two differences are prediction misses (one test's panic location, one assertion line), cited in the close with their runs; frozen predictions are not re-cut.
- **Why:** A prediction miss on a caught splice does not weaken the proof; re-cutting the prediction would.
- **Supersedes:** none

### rr-door-cap-split-plan-1 — the cap split, built as planned

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** provisional, pending the review round
- **Question:** The build planned the operator's cap split as a new commit: two keys replacing the one, the door's absent value 4, the coordinator's absent value held. Does it proceed as planned, and under which conditions?
- **Decision:** Proceed as planned, with the two key names accepted. The coordinator key's absent value is a named placeholder, held for the operator's pick, and no merge clear is given until that pick is recorded and built. No example in the README or docs shows a number for the coordinator's key that reads as advice. The normative texts wait for the pick and are written once. The weakness of the pin that reads `run_hosted`'s text is named in the close text.
- **Why:** The operator ruled the split and the door's default; the coordinator's default was still open, so the build carries it as a visible placeholder rather than a guess.
- **Supersedes:** none

### rr-door-starvation-odin-1 — the conclusive starvation run may go on odin

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** Owed t9/43's starvation run on mac-dev showed the effect but is not conclusive there. May the conclusive run go on odin?
- **Decision:** Yes, contained as the build's earlier odin measurement runs were: the build's own staged tree, one non-interactive script inside the fleet lock under the coordinator's token, the build's own folder only with nothing installed or changed and the shared base image untouched, and no network for the measurement. The driver script goes to the arbiter by hash first; a failed step goes back to the arbiter before any changed command. The arbiter added: IPv6 loopback is checked inside the container before the arms.
- **Why:** The measurement needs a host whose result settles the question, and the containment keeps a shared machine unchanged.
- **Supersedes:** none

### rr-door-cap-default-1 — the door's count is on at 4 by default

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** What does an absent door key mean?
- **Decision:** The door's per-source count is on, at 4. The number is computed, not measured: a quarter of the door's box-wide bound of 16 live connections, where a join holds one for at most about 15 s. The coordinator key's absent value is not decided here; it is held for the operator's pick.
- **Why:** A door that is configured is bounded from its first start, without a second key to remember.
- **Supersedes:** none

### rr-door-cap-split-1 — the door and the coordinator count a source separately

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** One per-source count across the box's door and coordinator lets an address's coordinator connections spend a joiner's allowance at the door, as the household run showed. Keep one count, or split it?
- **Decision:** Split it: one count per source for the door and one for the coordinator, under two keys that replace the one. Each is still a relay setting of its own with its own off, and SIGUSR1 re-reads both.
- **Why:** A join must not be locked out by its own household's ordinary coordinator connections.
- **Supersedes:** none; it refines rr-door-cap-setting-1, whose one setting becomes two. rr-door-cap-shared-1 still holds for each count.

### rr-door-already-current-1 — a third door event, for "already current"

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** The door's two approved event names cover an install and a refusal. Plan 2 says one line per decision, so the third answer, "already current", had no line. Add one?
- **Decision:** Yes. The door emits `door_already_current`, at `debug` and in the opt-in sink, naming the submitter's endpoint and the slot, like the other two.
- **Why:** Every decision then has its line, so a diagnosis with debug on sees all of them.
- **Supersedes:** none

### rr-door-reclaim-1 — the reclaim bound is a prune-pending mark

- **Date:** 2026-11-17
- **Decided by:** arbiter (its PROCEED of the build's plan), provisional pending the review rounds
- **Status:** in force
- **Question:** Owed t9/47 asks for a bound on reclaiming a hosted slot whose decision lock is held at every prune tick, from three candidates: a count of skipped ticks and then a bounded wait under the registry lock; a prune-pending mark that refuses new intakes; or a wait outside the registry lock. Which?
- **Decision:** The prune-pending mark. A tick that finds a slot due for reclaim but busy marks it; while marked, every new intake on it refuses as detached before it takes the decision lock; the next tick reclaims it, so N = 2 ticks. Prune never waits under the registry lock. It fails closed: the only intakes refused are on a slot already due for reclaim.
- **Why:** It bounds reclaim without letting one tenant's decision stall every other tenant's admission, and its only refusals fall on a slot that is about to be reclaimed anyway.
- **Supersedes:** none

### rr-door-cap-reread-1 — the cap is re-read on SIGUSR1

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** The per-source cap must be changeable without a new build. Re-reading it on SIGHUP would also clear every mesh's epoch floor, the replay guard, since SIGHUP already does that; a restart clears the floors too and drops every connection. How is the cap changed?
- **Decision:** The relay re-reads the cap's setting on SIGUSR1, and that signal touches nothing else. SIGHUP keeps its existing meaning. The relay operator's documentation names the signal, says that the log line showing the new value is the only confirmation, says that SIGHUP and a restart both clear the replay floors, and warns that SIGUSR1 sent to a binary older than the cap terminates it. Wiring `systemctl reload` to it is the box's own unit-file change, not this build's.
- **Why:** Retuning a connection limit must not silently drop a replay guard for every mesh on the box.
- **Supersedes:** none

### rr-door-events-1 — the door's event names and source value

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The door's build had to name the events its decisions emit in the relay's operational event stream, and the source value that tells a door install from a member's publish. What are they?
- **Decision:** `door_installed` and `door_refused`, both at `debug`, and the source value `door`, as the build proposed.
- **Why:** The names are part of the relay's event stream that operators read, so they were settled as text before the build shipped them.
- **Supersedes:** none

### rr-door-wire-1 — the door's wire format

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The door's first-run vehicle used a placeholder wire. What does the door speak?
- **Decision:** The vehicle's format, adopted as it was. The request is a big-endian `u16` voucher-token length, the token, then the signed snapshot's bytes. The answer is one byte, `0x01` for installed and `0x02` for already current. Every refusal is the connection closed with one fixed application code, 7, and an empty reason. Once a released seat speaks it, it is permanent; any change takes a new protocol name.
- **Why:** A wire a seat speaks cannot change under the same protocol name, so it was fixed before the first seat could speak it.
- **Supersedes:** none

### rr-door-cap-shared-1 — machines behind one address share the allowance

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The per-source cap counts a source as one IPv4 address or one IPv6 /64, so machines behind one address share one allowance. Is that acceptable, and what does it require?
- **Decision:** Yes, and it is documented. The proposal for the cap's default covers several machines behind one address, by a run or a stated calculation. A run checks whether a seat's connection to the coordinator is counted at all. The ADR's recorded basis for the default, the relay operator's documentation of the cap's key, and the PR's stated limits each say that machines behind one address share the allowance, and what a refusal looks like from the client.
- **Why:** A shared allowance is the cost of a cap that a single machine cannot dodge by changing its port; operators need to know it when they set the number.
- **Supersedes:** none

### rr-door-debug-defer-1 — debug lines name the endpoint and the slot only

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The door's decision lines are a diagnosis aid at `debug`, off by default. What may they carry in this build?
- **Decision:** The submitter's endpoint and the slot, and nothing that names a source address. The source address, where the lines go, the switch that turns them on and how long they are kept are deferred to owed t9/53, due before the door serves testers.
- **Why:** Adding an address to a relay's log reopens the relay's retention position; that is settled on its own, not inside the door's build.
- **Supersedes:** none

### rr-door-cap-setting-1 — the per-source cap is its own relay setting

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** Where does the per-source connection cap live in the relay's configuration?
- **Decision:** A relay setting of its own, separate from the door's table, with its own off, and changeable without a new build. It covers the box's coordinator endpoint whether or not the door runs. Its default, and what an absent key means, are proposed by the build from its measurements and decided by the operator.
- **Why:** The cap also changes a live path, the coordinator every relay box runs, so it must be tunable and switchable apart from the door.
- **Supersedes:** none

### rr-door-approve-1 — the relay door approved as behaviour, form 2b

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** Plan 2 of the join ceremony proposes a door on hosted relays that takes a newer signed member list from a machine that list names. Is it approved, and in which form?
- **Decision:** Approved as behaviour, from the plain words given with each normative text, in form 2b: a separate endpoint under the door's own key, a member of no mesh. The ADR 0028 amendment, the invariant, the rule-file headline and the protocol registry row land word for word, with the arbiter's line check. Rule 8 (the transport's memory of refused machines) stays open until three more measurements.
- **Why:** The form under its own key never changes what a member's endpoint dials, and every forgotten step fails closed to the by-hand copy.
- **Supersedes:** none
