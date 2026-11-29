| Id | Date | Decision |
|---|---|---|
| rr-k2-close-reasons-1 | 2026-11-28 | Operator: a host ssh session that its dial capability's revocation or expiry ends closes with two new reasons, `capability_revoked` and `capability_expired`; the cut covers expiry as well as revocation. [§](#rr-k2-close-reasons-1--how-a-host-ssh-session-ended-by-its-dial-capability-closes) |
| rr-k2-tracker-texts-1 | 2026-11-28 | Arbiter and operator: future/0114 closes on a fresh re-proof with no code change; future/0111's text is corrected and it stays Open; the approval runner test's missed deadline is filed as owed t13/112, a goal and not a gate on any release; the audit rows every revocation adds per live relay or tunnel are filed as owed t13/113, after 1.0. [§](#rr-k2-tracker-texts-1--four-tracker-items-settled-with-the-host-ssh-relay-fix) |
| rr-k2-review1-pins-1 | 2026-11-29 | Arbiter: from the host ssh relay fix's first review, two pins are added, one for revoking the dial capability's parent from another session and one for closing the other session that holds that parent, and two helpers with one caller each are inlined, with no change in behaviour. [§](#rr-k2-review1-pins-1--two-pins-and-two-inlined-helpers-from-the-first-review) |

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
- **Why:** The egress tunnels already pin both cases (owed/release-readiness/t13/04); without them, a regression that stops a cascade or a session close from reaching the dial capability would leave every existing ssh pin passing. The helpers break a written code convention and cost nothing to inline.
- **Supersedes:** none
