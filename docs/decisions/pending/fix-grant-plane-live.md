| Id | Date | Decision |
|---|---|---|
| rr-k2-close-reasons-1 | 2026-11-28 | Operator: a host ssh session that its dial capability's revocation or expiry ends closes with two new reasons, `capability_revoked` and `capability_expired`; the cut covers expiry as well as revocation. [§](#rr-k2-close-reasons-1--how-a-host-ssh-session-ended-by-its-dial-capability-closes) |
| rr-k2-tracker-texts-1 | 2026-11-28 | Arbiter and operator: future/0114 closes on a fresh re-proof with no code change; future/0111's text is corrected and it stays Open; the approval runner test's missed deadline is filed as owed t13/112, a goal and not a gate on any release; the audit rows every revocation adds per live relay or tunnel are filed as owed t13/113, after 1.0. [§](#rr-k2-tracker-texts-1--four-tracker-items-settled-with-the-host-ssh-relay-fix) |
| rr-k2-review1-pins-1 | 2026-11-29 | Arbiter: from the host ssh relay fix's first review, two pins are added, one for revoking the dial capability's parent from another session and one for closing the other session that holds that parent, and two helpers with one caller each are inlined, with no change in behaviour. [§](#rr-k2-review1-pins-1--two-pins-and-two-inlined-helpers-from-the-first-review) |
| rr-k2-hostkey-pin-first-1 | 2026-11-29 | Operator: a host ssh dial whose capability is revoked or expires during the dial keeps the target's first-seen host-key pin; the pin rung stays before the pre-switch re-check, as recorded in t13/14's close text. [§](#rr-k2-hostkey-pin-first-1--the-host-key-pin-stays-before-the-pre-switch-re-check) |
| rr-k2-recheck-fail-closed-1 | 2026-11-29 | Operator: a live host ssh relay whose re-check fails for any reason other than revocation or expiry, a failed audit append included, closes with `error`, fail-closed, as the egress tunnels do. [§](#rr-k2-recheck-fail-closed-1--any-other-re-check-failure-cuts-the-relay) |
| rr-k2-review1-picks-1 | 2026-11-29 | Operator: from the host ssh relay fix's first review, the changelog entry moves to Security with an approved body; the copied expiry wait is filed as owed t13/115, fixed with t13/113; the mesh rules headline and future/0111's header are corrected in approved wording; the expiry pin's 6 s wait stays. [§](#rr-k2-review1-picks-1--the-other-picks-from-the-first-review) |
| rr-k2-delta1-picks-1 | 2026-11-29 | Operator: from the host ssh relay fix's first delta review, the gap that `attenuate` bounds only the grant, not a child's expiry or binding, is filed as owed t13/117, which blocks the release; t13/14's close says the expiry that ends a relay is the dialed capability's own; the changelog names the start of the stderr line. [§](#rr-k2-delta1-picks-1--attenuates-unbounded-expiry-and-binding-and-the-stderr-line) |
| rr-k2-delta2-picks-1 | 2026-11-29 | Operator: owed t13/117 is not blocking, as future/0175 is, because attenuating adds no authority while `CapabilityIssue` is unbounded in v1; it keeps the expiry axis and cites 0175 for the binding axis. Supersedes rr-k2-delta1-picks-1 in part. [§](#rr-k2-delta2-picks-1--owed-t13117-is-not-blocking-as-future0175) |

### rr-k2-close-reasons-1 — how a host ssh session ended by its dial capability closes

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the options recommended to them
- **Status:** in force
- **Question:** The host ssh dial door's relay now re-checks its `SshDial` capability after a revocation (owed/release-readiness/t13/14). When that check fails, which `SshClosed.reason` does the client receive, and does the capability's expiry end the relay too?
- **Decision:** Two new append-only reasons, `capability_revoked` and `capability_expired`, the egress proxy's refusal words for the same two events. Expiry ends the relay as revocation does, as it already ends the egress tunnels (owed/release-readiness/t13/04). The normative list of reasons gains the two once the operator approves its wording.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: the operator's terminal names the cause, where the existing `error` would read like a stream fault; no new word is coined; and the other door into a seat already ends a session at its capability's expiry.
- **Supersedes:** none

### rr-k2-tracker-texts-1 — four tracker items settled with the host ssh relay fix

- **Date:** 2026-11-28
- **Decided by:** the arbiter for future/0114's close; the operator, choosing the options recommended to them, for future/0111, owed t13/112 and owed t13/113
- **Status:** in force
- **Question:** The lane that fixed owed/release-readiness/t13/14 found future/0114 already fixed on main, future/0111 mostly fixed, and a daemon test that missed its deadline once in one of its gate runs; and its fix, like owed/release-readiness/t13/04's, writes a `capability.checked` row per live relay on every revocation. What does the lane do with each?
- **Decision:** future/0114 closes in this change, with no code change, on a fresh splice re-proof against the current tree: its fix landed in the gortyn/phase-6 security review and the item's text was never updated. future/0111 gains no tests here: its text is corrected to say what is fixed, by which commits, and which of its required cases are not yet audited, and it stays Open. The test's missed deadline is filed as owed release-readiness/t13/112, stating what was seen and no cause; its Blocking is a goal, not a gate on any release. The audit rows are filed as owed release-readiness/t13/113, for both the host ssh relays and the egress tunnels: measure first, then bound; its Blocking is after 1.0.
- **Why:** A close needs a proof made against the current tree, not only the original fix's run. For the other three, the operator picked the recommended options and gave no reason of their own. The reasons shown with them: 0111's flag is descriptive and no verdict reads it, so its audit fits a small lane of its own; the test failed once and passed on a re-run, so a measurement comes before any fix; the audit rows' growth is read from the code and not measured, so a measurement comes before a bound, and the item comes back to the operator if the measured growth is large.
- **Supersedes:** none

### rr-k2-review1-pins-1 — two pins and two inlined helpers from the first review

- **Date:** 2026-11-29
- **Decided by:** the arbiter
- **Status:** in force
- **Question:** The first review of the host ssh relay fix (owed/release-readiness/t13/14) found that the relay's close reason claims a cut on a revoke "from any session or by a cascade", while every pin revokes the dial capability itself; and that two helpers each have one caller, against the repo's rule on premature helpers. What does the change add?
- **Decision:** Two pins in `crates/proxenos-kernel/tests/integration/ssh.rs`: revoking the parent of the dial capability from another session cuts a live relay, and closing another session that holds that parent cuts it too, because the session close revokes its root and the cascade reaches the child the relay dialed with. Each pin's splice is predicted before it runs. The test helper `revoke_frame` is inlined into `revoke`, and `DialJudge::expired` into the pre-switch condition, with no change in behaviour.
- **Why:** The egress tunnels already pin the parent's cascade and a close of the tunnel's own session (owed/release-readiness/t13/04); without them, a regression that stops a cascade or a session close from reaching the dial capability would leave every existing ssh pin passing. The helpers break a written code convention and cost nothing to inline.
- **Supersedes:** none

### rr-k2-hostkey-pin-first-1 — the host-key pin stays before the pre-switch re-check

- **Date:** 2026-11-29
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** The first review of the host ssh relay fix (owed/release-readiness/t13/14) found that a dial whose `SshDial` is revoked or expires during the dial still writes a first-seen host-key pin before the pre-switch re-check refuses it, and proposed running the re-check first. Does the order change?
- **Decision:** No. The pin rung stays before the pre-switch re-check; the deviation recorded in t13/14's close text stands.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: with the re-check last, no byte is relayed under a revocation that lands before the switch, the pin rung included; the reviewer's order would trade that for no pin on a refused dial, and the pin is a trust record about the target, not authority.
- **Supersedes:** none

### rr-k2-recheck-fail-closed-1 — any other re-check failure cuts the relay

- **Date:** 2026-11-29
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** The first review of the host ssh relay fix found that a re-check failing for a reason other than revocation or expiry, a failed `capability.checked` append on a check that would pass included, cuts every live relay with `error`. Does the relay keep running on such a failure?
- **Decision:** No. The relay stays fail-closed: any other re-check failure closes it with `error`, as written in t13/14's close text.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reasons shown with it: the egress tunnels on main cut on any re-check error the same way, and a bounded retry before the cut is already a candidate fix in owed/release-readiness/t13/113, for both doors.
- **Supersedes:** none

### rr-k2-review1-picks-1 — the other picks from the first review

- **Date:** 2026-11-29
- **Decided by:** operator, choosing the options recommended to them
- **Status:** in force
- **Question:** The first review of the host ssh relay fix raised four more points: the changelog entry's section and its claim about expiry, the expiry wait copied from the egress proxy, the mesh rules headline and future/0111's header still saying the `counted` flag can follow a newer set, and the expiry pin's 6 s wall-clock wait. What does the change do with each?
- **Decision:** The changelog entry is filed under Security, as its egress twin is, with a body the operator approved by name that says `proxenos-ssh` mints its dial capability without an expiry. The copied wait is filed as owed release-readiness/t13/115, fixed with owed t13/113, which changes both loops; that PR also adds the egress pin this change's ssh pins have and the egress tunnels lack, closing another session that holds the parent, with its splice. The headline's parenthesis and future/0111's title and `Blocking:` line are corrected in wording the operator approved by name; 0111 stays Open. The invariants' pin list for the dial door names the two new pins, in wording the operator approved by name. The expiry pin's wait is unchanged; its load sensitivity is owed t13/112's class.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: revoked authority still carrying bytes is the same class of fix as the egress twin; a shared helper is a cross-crate change to merged, pinned egress code, and t13/113 already changes both loops; the headline and 0111's header contradicted this change's own 0111 section; the wait was widened by an earlier review fix.
- **Supersedes:** none

### rr-k2-delta1-picks-1 — attenuate's unbounded expiry and binding, and the stderr line

- **Date:** 2026-11-29
- **Decided by:** operator, choosing the options recommended to them, and approving the new item's `Blocking:` wording by name
- **Status:** partly superseded by rr-k2-delta2-picks-1
- **Question:** The first delta review of the host ssh relay fix (owed/release-readiness/t13/14) found that a child capability made by `attenuate` is not bounded by its parent's expiry, that neither live door reads an ancestor's expiry, that a child's binding may differ from its parent's, and that the changelog's stderr line is only the start of the line the client prints. What does the change do with each?
- **Decision:** The expiry and binding findings are filed together as owed release-readiness/t13/117, Gate RELEASE, Severity low, with its `Blocking:` line in wording the operator approved by name; nothing in the engine changes in this PR. t13/14's close gains one clause: the expiry that ends a relay is the dialed capability's own, and an ancestor's is t13/117's. The changelog says the client prints a line starting `proxenos-ssh: relay closed: capability_revoked`, in wording the operator approved by name. The review's other findings are answered without a change.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: both gaps are older than this change and reach every capability door, so a fix is an engine decision of its own, with one open decision per axis; the relay's own expiry arm is correct as written; the client's real line carries the byte counts after the reason.
- **Supersedes:** none

### rr-k2-delta2-picks-1 — owed t13/117 is not blocking, as future/0175

- **Date:** 2026-11-29
- **Decided by:** operator, choosing the option recommended to them, and approving the new `Blocking:` wording by name
- **Status:** in force
- **Question:** The second delta review of the host ssh relay fix found that future/0175 already tracks the binding half of owed t13/117 as not blocking, because attenuating needs the owner's `CapabilityIssue`, which is unbounded in v1 (ADR 0007 D2) and can mint the same child directly; the same holds for the expiry half. Does t13/117 still gate the release?
- **Decision:** No; this supersedes rr-k2-delta1-picks-1's Gate RELEASE line for t13/117. t13/117's `Blocking:` line is "Not blocking; no gain in v1." with that reason and the trigger of a bounded `CapabilityIssue`, in wording the operator approved by name. The item keeps the expiry axis; its binding half is one sentence that cites future/0175. Its bounds gain the no-new-authority sentence and say a session close reaches the children only when it runs (a crash leaves it unrevoked, future/0175), and it lists foundation/phase-2's non-goal as related. t13/14's clause stays. The review's two other findings are answered without a change, and there is no third delta.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reasons shown with it: the earlier pick was made without future/0175 in view; no one but the owner can attenuate in v1, and the owner can already issue the same capability directly.
- **Supersedes:** rr-k2-delta1-picks-1 (in part: t13/117's Gate RELEASE line and its binding text)
