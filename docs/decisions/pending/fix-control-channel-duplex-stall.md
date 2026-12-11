| Id | Date | Decision |
|---|---|---|
| rr-929-delta3-triage-1 | 2026-12-11 | Arbiter: of the seven points in this change's third delta review, one commit fixes four test points and the relay's doc comment (the scrub pin reads through the value's buffer pointer, since a string has no pointer method of its own; the dead-channel pin's comment claims only what it observes; the full-FIFO pins check the guest still sending just before their trigger; the relay's doc comment names the client that does not read), t13/155 gains a candidate fix, and the rest stand. [§](#rr-929-delta3-triage-1--the-third-deltas-fixes-ride-one-commit) |
| rr-929-delta2-triage-1 | 2026-12-11 | Arbiter: of the nine points in this change's second delta review, three test fixes and two text changes to owed item t13/155 ride one commit (the scrub pin reads through a pointer taken after the scrub; the full-FIFO pins wait while the guest is still in its send loop; the dead-channel pin waits for the FIFO's receiver to drop instead of starting attaches; t13/155 says which disconnect clears the stall and adds two inferred bounds), and the other four stand. [§](#rr-929-delta2-triage-1--the-second-deltas-test-fixes-ride-one-commit) |
| rr-929-fix1-precheck-1 | 2026-12-11 | Arbiter: of the lens round's seven pre-check points on this change's review fix and t13/155 part 1, three are fixed in one commit (the full-FIFO pins wait until the FIFO is full; the repo-correctness-hardening note names the path N5's pin modelled; t13/155 part 1's entry names the ruling it partly supersedes), the pins' run ids ride the record commit, and the other three stand. [§](#rr-929-fix1-precheck-1--the-lens-rounds-three-fixes-ride-one-commit) |
| rr-929-t155p1-1 | 2026-12-11 | Operator: this change also fixes the first part of owed/release-readiness/t13/155, the attach relay's hang-up that waited on a full outgoing FIFO when the client disconnected or the daemon shut down, in its own commit; the second part, a connected client that stops reading, stays owed. [§](#rr-929-t155p1-1--this-change-fixes-the-hang-up-part-of-t13155) |
| rr-929-fable1-triage-1 | 2026-12-10 | Arbiter: of the nine findings in this change's first review, three are fixed in it (the relay dropped queued output when input met a dead control channel; the scrub pin could not tell a zeroize from an empty value; the relay's other ends had no pins), the R21/N5 close gets a dated note, and the other five stand as filed, ruled or covered later. [§](#rr-929-fable1-triage-1--the-first-reviews-three-code-findings-are-fixed-in-this-change) |
| rr-stall-build-inv-1 | 2026-12-10 | Operator: the credential-scrub paragraph in invariants.md is reworded in this change, since the split made two of its claims untrue: it names the writer's send-then-scrub and limits the only-window claim to a successful send, and it says a frame dropped unsent is not zeroized. [§](#rr-stall-build-inv-1--the-credential-scrub-invariant-is-reworded-in-this-change) |
| rr-stall-build-p2-1 | 2026-12-10 | Arbiter: the attach relay's pin uses a program that writes its output before it reads its input, since a program that echoes its input at once does not stall a one-loop relay once the owner is split; the relay split stays. [§](#rr-stall-build-p2-1--the-relay-pin-uses-an-output-before-input-program) |
| rr-st-plan-1 | 2026-12-10 | Arbiter: the plan for owed/release-readiness/t13/151 is accepted with four conditions, among them that the zeroize after a `CredentialEnv` send is pinned by a test through the one function the writer uses. [§](#rr-st-plan-1--the-plan-for-t13151-is-accepted-with-four-conditions) |

### rr-929-delta3-triage-1 — the third delta's fixes ride one commit

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The change's third delta review, over the second delta's fixes, raised five inline findings and two more in its summary. The first is that the scrub pin's read, as the second delta's ruling worded it, goes through the empty string's pointer, which may read no bytes. Which are fixed, and which stand?
- **Decision:** One commit fixes five points. The scrub pin takes its pointer from the value's byte buffer, writing nothing through it, and its safety comment argues where the pointer comes from, why the buffer is live, and the text contract. The dead-channel pin's comment claims only that a forward fails once the owner's FIFO receiver is dropped. The full-FIFO pins check, just before their trigger, that the guest is still sending, and the flag uses relaxed ordering. The relay's doc comment says the sandbox's death ends it only once the downstream loop is not waiting on a client that does not read. t13/155 gains a candidate fix: a deadline on that send once input has met a dead channel. The uncited runs stand as ruled, and the relay that outlives its sandbox stays declined, with no new fact.
- **Why:** The second delta's ruling named a call that is unsound for a string; a pin that reads through it proves nothing, and the comments must claim no more than the code shows.
- **Supersedes:** rr-929-delta2-triage-1 (in part: the scrub pin's read)

### rr-929-delta2-triage-1 — the second delta's test fixes ride one commit

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The change's second delta review, over the commits since its first review, raised three inline findings and six more in its summary, most of them on this change's own last fixes. Which are fixed, and which stand?
- **Decision:** Three test fixes and two text changes to owed item t13/155 ride one commit. The credential-scrub pin reads each value's bytes through a pointer taken after the scrub, so the read does not rest on a pointer the scrub's write may have invalidated. The full-FIFO pins' helper waits for a full FIFO while the guest is still in its send loop, shown by a flag the guest sets after its sends, since a guest past them reads the FIFO. The dead-channel pin waits for the FIFO's receiver to drop instead of starting attaches until one fails. t13/155's gap says which disconnect clears the stall, and that another attach's relay waiting on the full FIFO sees its client go late; its bounds add that line and, inferred, that since this change a client that stays connected but stops reading keeps its relay after the sandbox is gone. The R21/N5 close keeps its dated note, the run ids ride the record commit, the hang-up's unbounded wait is already a bound, and the output-send pin's inferred precondition stands as disclosed.
- **Why:** A pin's read must be sound and its precondition observed, or a pass proves nothing; the text changes make the owed item say no more than the code does. The rest were already ruled, recorded, or bring no new fact.
- **Supersedes:** none

### rr-929-fix1-precheck-1 — the lens round's three fixes ride one commit

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The local round over the review fix and t13/155 part 1 raised seven points, none major. Which are fixed now, and which stand?
- **Decision:** Three are fixed in one commit, with no second round. The two full-FIFO pins wait, under their deadline, until the outgoing FIFO has no room and the guest is still blocked, and fail if that never happens, instead of sleeping a fixed time; the helper keeps the control channel alive. The repo-correctness-hardening note says the split removes the path N5's pin modelled, since N5 names a mutex held across a bounded send. The t13/155 part 1 entry names the earlier ruling it supersedes in part. The pins' discrimination run ids go into t13/155 and the record with the record commit. The output-send pin's mid-send precondition stays inferred, the relay keeps waiting after a failed forward (an owner panic is a known edge, and a client that never reads is t13/155's second part), and the review fix carries no Introduced-in.
- **Why:** A pin that can pass without reaching its precondition proves nothing on a slow runner, and a dated note must name the mechanism its PRD defines. The rest are inferred and marked so, or already owed.
- **Supersedes:** none

### rr-929-t155p1-1 — this change fixes the hang-up part of t13/155

- **Date:** 2026-12-11
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed item t13/155 has two parts. In the first, the attach relay's hang-up, sent when the client disconnects or the daemon shuts down, waits on a full outgoing FIFO while the relay still holds the attach's event channel, so the owner's reader stays parked and the sandbox's control plane stays stalled. In the second, a client that stays connected but stops reading stalls it. Does this change take the first part?
- **Decision:** Yes, as its own commit. The relay sends every hang-up only after it has released the attach session and its event channel, so the owner's reader can drain the guest's output while the hang-up waits. Two pins cover a disconnect and a shutdown with the FIFO full, each proved with a splice that keeps the session across the hang-up. The owed item is narrowed to the second part, which stays owed.
- **Why:** The first part is a small change on the relay this change already rewrites, and it can be proved with a pin on the existing rig. The second part needs per-consumer isolation on the owner's reader, a larger design.
- **Supersedes:** rr-929-fable1-triage-1 (in part: the disconnect-with-a-full-FIFO wedge it left owed as t13/155)

### rr-929-fable1-triage-1 — the first review's three code findings are fixed in this change

- **Date:** 2026-12-10
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The change's first review raised nine findings. Which are fixed in this change, and which stand?
- **Decision:** Three are fixed in one commit. The relay's input loop no longer ends the relay when input meets a dead control channel, so the output and the exit already queued still reach the client. The credential-scrub pin reads each value's bytes, so emptying a value without zeroizing it fails the pin. Each of the relay's other ends gets a pin: a client that goes, a failed send to the client, shutdown, and a dead control channel. A dated note at the R21/N5 close of the repo-correctness-hardening PRD says the split removed N5's mechanism. The other five stand: the disconnect-with-a-full-FIFO wedge and the frames dropped unscrubbed are already owed items (t13/155 and t13/154), the missing `Introduced-in:` trailers ride the record commit, the VM transports are covered by the live legs at the final head, and the session's input methods are one-line forwards to the new input handle.
- **Why:** The first was a behaviour change this change introduced, and the other two were pins that did not prove what they were said to prove. Each of the rest is already filed, ruled, or covered by a later step.
- **Supersedes:** none

### rr-stall-build-inv-1 — the credential-scrub invariant is reworded in this change

- **Date:** 2026-12-10
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan left the credential-scrub paragraph of invariants.md unchanged. The change's local review then found it untrue in two places: it names a send call the split replaced, and it calls the encoder's buffer the only window where a credential stays unscrubbed, while a frame dropped unsent (a failed send, the writer dropped mid-send, a frame still queued when the owner ends) is never scrubbed, one of those exits new with the split. Is the paragraph reworded now?
- **Decision:** Yes, in this change. The paragraph names the writer's send-then-scrub, says the scrub follows a successful send, limits the only-window claim to after a successful send, and adds that a frame dropped unsent is not zeroized, pointing at the owed item for those exits.
- **Why:** A new fact from the review: the earlier keep-it decision rested on the paragraph still being true, and it no longer was.
- **Supersedes:** none

### rr-st-plan-1 — the plan for t13/151 is accepted with four conditions

- **Date:** 2026-12-10
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan splits the daemon's control-channel owner and its attach relay into one loop per direction. Is it accepted, and is the zeroize after a `CredentialEnv` send, which no test pins, pinned in this change?
- **Decision:** Accepted, with four conditions. (1) The zeroize is pinned: the writer's send-then-scrub becomes one function and the test is its second caller. (2) The residual head-of-line, where one attach client that stops reading its output backs up that sandbox's control plane, is filed as an owed item in this change, not only named in the close text. (3) If the operator picks an owed item for the zeroize's drop-without-zeroize exits, it is filed in this change too. (4) Every live leg runs on a throwaway daemon kept apart from the installed one, under the quiet hold, after the disk-floor check.
- **Why:** A pin on the scrub is a test, reversible, and the scrub's code moves in this change; the residual stall is a known limit that needs an owner, not a line.
- **Supersedes:** none

### rr-stall-build-p2-1 — the relay pin uses an output-before-input program

- **Date:** 2026-12-10
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan's pin for the attach relay modelled a program that echoes each input chunk twice. With the owner task split and the relay restored to one loop, that pin still passed, so it did not show the relay split is needed. A program that writes all its output before it reads any input, while the client has already sent a large input, does stall the one-loop relay and passes with the split. Which model does the pin use, and does the relay split stay?
- **Decision:** The pin uses the output-before-input program, and its doc says why the echo model does not discriminate. The relay split stays. The record and the close text correct the plan's inferred claim with both measurements, and the change's description lists this as a deviation from the plan.
- **Why:** A pin must fail on the code it guards against; the echo model does not, and the output-before-input program is a real shape (a program that prints before it reads its input).
- **Supersedes:** none
