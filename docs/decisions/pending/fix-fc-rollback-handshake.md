| Id | Date | Decision |
|---|---|---|
| rr-k3-t11-09-plan-1 | 2026-11-28 | Arbiter, with the operator's pick on the caller's error: Firecracker's future/0155 rollback forfeits all five pending handshake maps before its close, through one helper shared by the three Firecracker sites, and its caller's error names the sandbox as possibly still running while the entry survives, in the other three tiers' words. [§](#rr-k3-t11-09-plan-1--firecrackers-rollback-forfeits-the-handshake-first) |
| rr-889-review1-1 | 2026-11-29 | Arbiter, with the operator's picks: #889's first review is answered with a test through `create` that adds no production hook, and with the egress step asserted. The pending-map list and the rollback order repeated across tiers are tracked as one new owed item (t11/12), Blocking after 1.0, not refactored here. Owed t11/10's Blocking clause on t11/09 is reworded as fixed. [§](#rr-889-review1-1--889s-first-review-a-test-through-create-and-the-tier-copies-tracked) |
| rr-889-delta1-1 | 2026-11-29 | Arbiter, with the operator's pick on two declines: on #889's first delta review, the through-`create` pin asserts that the sandbox's nonce is still pending when `sandbox.created` is refused, so it cannot pass because the nonce was never armed. The fake VMM stays found beside the test binary, and the test audit wrappers are not shared. rr-k3-t11-09-plan-1's reason that one list means a new pending map is added once is replaced: the list has copies, tracked in owed t11/12. [§](#rr-889-delta1-1--889s-first-delta-the-through-create-pins-premise-two-declines) |
| rr-889-delta2-triage-1 | 2026-11-29 | Arbiter, with the operator's picks: on #889's second delta review, future/0155's Resolved clause is reworded to name the owed t11/09 residual fixed at #889, the through-`create` pin's Discrimination paragraph names its premise assert, and owed t11/12's stale line cite is corrected; the lock-order and panic-in-append findings are declined. Its first answer on the AVF fifth map is replaced by rr-889-avf-retract-1. [§](#rr-889-delta2-triage-1--889s-second-delta-a-reword-a-comment-a-cite-two-declines) |
| rr-889-avf-retract-1 | 2026-11-29 | Arbiter, with the operator's corrected pick: AVF's forfeit of the fifth pending map is already proved at T13m, so no new owed item is filed; the dated note on T13e's close text cites that proof, and the AVF pin's stale four-map assert message is one hardening clause in owed t11/12. [§](#rr-889-avf-retract-1--the-avf-fifth-map-proof-exists-no-new-item) |

### rr-k3-t11-09-plan-1 — Firecracker's rollback forfeits the handshake first

- **Date:** 2026-11-28
- **Decided by:** arbiter; the operator on the caller's error
- **Status:** partly superseded by rr-889-delta1-1
- **Question:** How does owed t11/09 close: which pending maps the failed create's rollback drops and when, whether the three Firecracker removal sites share one list, and whether the caller's error on a surviving sandbox gains the suffix the other three tiers return?
- **Decision:** The rollback drops all five pending maps (the item named four; the egress refusal-notice map was added after it was filed) before `close_vm` runs, through one `forfeit_pending_handshake` used by the rollback, `close_vm`'s claimed path and the pre-start rollback, with no other behaviour change. While the sandbox's entry survives the close, the caller's error adds the other three tiers' words; when the VM is confirmed gone it stays bare (the operator's pick, paraphrased). Provisional pending the pull request's review.
- **Why:** a sandbox whose create was reported failed must not complete its handshake in the close's observation window, and one list means a new pending map is added once.
- **Supersedes:** none

### rr-889-review1-1 — #889's first review: a test through create, and the tier copies tracked

- **Date:** 2026-11-29
- **Decided by:** arbiter; the operator's picks
- **Status:** in force
- **Question:** How do the first review's findings on #889 close? They are: no test drives `create`'s own call into the rollback; the pin never registers an egress policy; the pending-map list is repeated in other tiers and supervisors, and so is the rollback order; and owed t11/10's Blocking line still calls t11/09 open.
- **Decision:** A new unit test drives `create` itself, with the crate's fake VMM and a test-local audit log that makes the close unobservable. No production hook is added: that was the operator's pick, and a test-only switch is the fallback only if this test cannot discriminate. The existing pin gains a registered egress policy, so egress-first is asserted while the close is held. The helper's doc names the other copies of the five-map list. A single list on the control host and a shared rollback order are not built in this pull request. They are one new owed item, t11/12, whose Blocking is after 1.0 (the operator's pick, paraphrased). Owed t11/10's Blocking clause on t11/09 is reworded to say it is fixed, in the operator's wording.
- **Why:** the fix must be pinned where it is called, not only where it is defined. A missed copy of the map list would bring back the t11/09 shape on one tier, but no copy is wrong today, and a cross-tier change needs proofs on every tier.
- **Supersedes:** none

### rr-889-delta1-1 — #889's first delta: the through-create pin's premise, two declines

- **Date:** 2026-11-29
- **Decided by:** arbiter; the operator on the two declines, choosing the option recommended to them
- **Status:** in force
- **Question:** How do the first delta review's findings on #889 close? It found that the through-`create` pin never checks that the nonce was armed when the append was refused; that the fake VMM is found by its path beside the test binary; that the test audit wrapper is a third copy; and that rr-k3-t11-09-plan-1's reason, one list so a new pending map is added once, no longer holds.
- **Decision:** The test's audit wrapper records the VMM's pid and then asserts that the sandbox's nonce is pending before it refuses `sandbox.created`; the other four maps stay checked absent only, as the test says. The fake VMM stays found by its path (a workspace build makes it, and its absence fails the test), and the three wrappers, in two backends' unit tests and one integration crate, are not merged: both are the operator's pick. On Firecracker the one helper covers the backend's own removers (the create rollback, `close_vm`'s claimed path and the pre-start rollback); the supervisor walk-back and the other tiers keep their own copies of the list, tracked in owed t11/12.
- **Why:** a pin whose premise is not asserted can pass for another reason after a later change. The operator picked the recommended option for the two declines and gave no reason of their own; the reasons shown with it: the lookup is documented and its absence fails the test, never skips it; the three wrappers differ and live in three scopes.
- **Supersedes:** rr-k3-t11-09-plan-1 (in part: its reason "one list means a new pending map is added once"; the list has copies, tracked in owed t11/12)

### rr-889-delta2-triage-1 — #889's second delta: a reword, a comment, a cite, two declines

- **Date:** 2026-11-29
- **Decided by:** arbiter; the operator's picks
- **Status:** in force, but for its answer on the AVF fifth map (replaced by rr-889-avf-retract-1)
- **Question:** How do the second delta review's findings on #889 close? It found four things in the delta's text. First, the dated note on T13e's close records AVF's fifth pending map without saying whether that map's forfeit was proved. Second, future/0155's new Resolved clause reads as if Firecracker's T7a resolution was incomplete, and it cites a pull request not yet merged. Third, the through-`create` pin's Discrimination paragraph does not name its premise assert. Fourth, owed t11/12 cites the Firecracker helper one line off. It also raised two test-robustness points: the test audit log takes the entry map's write lock before the nonce map's read lock, and the premise assert panics inside the append that `create` awaits.
- **Decision:** future/0155's clause names the owed t11/09 residual, fixed at #889. The Discrimination paragraph gains one comment sentence for the premise assert's splice. t11/12's cite moves to the helper's line. The lock-order and panic-in-append points are declined: no path holds the nonce map while waiting for the entry map, and the recorded red already unwinds through `create`. The first answer on the AVF fifth map, a new release-blocking owed item, rested on a reading that missed T13m's proof and is replaced by rr-889-avf-retract-1.
- **Why:** the reworded clause states that the fix completes a residual filed after T7a. The comment keeps the premise assert from reading as redundant. Changing the test code for the declined points would reopen its proofs for no reachable failure.
- **Supersedes:** none

### rr-889-avf-retract-1 — the AVF fifth-map proof exists; no new item

- **Date:** 2026-11-29
- **Decided by:** arbiter; the operator's corrected pick
- **Status:** in force
- **Question:** Is a new release-blocking owed item needed for AVF's forfeit of the fifth pending map, now that T13m's live AVF splice is found to have proved it at a five-map head with that code unchanged since?
- **Decision:** No new owed item. The dated note on T13e's close text says the fifth map's forfeit is proved at T13m, naming the splice and its head. The AVF pin's assert message, which still names four maps while asserting five, is one hardening clause in owed t11/12.
- **Why:** the proof exists and still applies; what remains is a stale message, not an unproved behaviour.
- **Supersedes:** rr-889-delta2-triage-1 (in part: its answer on the AVF fifth map)
