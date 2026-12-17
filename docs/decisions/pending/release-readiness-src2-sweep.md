| Id | Date | Decision |
|---|---|---|
| rr-src2-posture-v7-approved-1 | 2026-12-12 | Operator: the security posture statement, redrafted after the second local round and the pull-request review, is approved by name at its committed text, replacing the earlier approved text; rr-sweep-picks-1's Why no longer states class rules. [§](#rr-src2-posture-v7-approved-1--the-security-posture-statement-approved-after-review) |
| rr-935-review1-triage-1 | 2026-12-12 | Arbiter, triaging the pull-request review and the second local round: the security posture statement's rows found narrower or wider than their items, its intros and its re-sweep steps are redrafted for the operator's approval; no item is added or removed. [§](#rr-935-review1-triage-1--the-pull-request-reviews-triage) |
| rr-src2-posture-v6-approved-1 | 2026-12-12 | Operator: the security posture statement is approved by name at its committed text, replacing the earlier approved text; the follow-ups paragraph is approved as worded. [§](#rr-src2-posture-v6-approved-1--the-redrafted-security-posture-statement-approved) |
| rr-src2-round1-triage-1 | 2026-12-12 | Arbiter, triaging the SRC-2 branch's local review round: R23's durable half, closed with #796, leaves the security posture statement; rr-sweep-picks-1's fault exception names only the case fixed first; the statement's rows found wider or narrower than their items are redrafted for the operator's approval. [§](#rr-src2-round1-triage-1--the-src-2-local-rounds-triage) |
| rr-src2-posture-approved-1 | 2026-12-12 | Operator: the security posture statement is approved by name at its committed text; the PRD SRC-2 pointer and the follow-ups sentence are approved as worded. [§](#rr-src2-posture-approved-1--the-security-posture-statement-and-its-pointers-approved) |
| rr-src2-list2-picks-1 | 2026-12-12 | Operator, on the SRC-2 sweep's items that had no pick: each is accepted and named in the security posture statement, except a Windows key-file item, which joins the items fixed before the first signed Windows binary, and a `cookie` advisory, which is fixed before the source gate by a lockfile bump; the `rsa` advisory's earlier acceptance covers all four of its alerts; the Blocking line for the Windows items is approved as worded. [§](#rr-src2-list2-picks-1--the-src-2-sweeps-unpicked-items) |
| rr-go-public-picks-2 | 2026-12-11 | Operator: the last go-public picks. Owed t9/94 and future/0305 do not block the flip; every non-main branch is reviewed one by one before the flip, with no bulk delete; the follow-ups fleet item's never-approve sentence is REL-3's written rule, with one line in the agent workflow doc; the accepted-risk lines for REL-10 and SRC-6 and CONTRIBUTING's line are approved as worded. [§](#rr-go-public-picks-2--the-last-go-public-picks) |
| rr-go-public-picks-1 | 2026-12-11 | Operator, on go-public picks: `future/0325` stays a gate on the first release and does not block the source gate. [§](#rr-go-public-picks-1--future0325-is-a-release-gate-only) |
| rr-sweep-picks-1 | 2026-11-28 | Operator, on the security sweep's 80 open items outside denial of service and address disclosure, grouped by gravity: nine are fixed before the source gate; eight Windows items are accepted at the source gate and fixed before the first signed Windows binary; the other 63 are accepted and named in the security posture statement. [§](#rr-sweep-picks-1--the-security-sweeps-picks) |

### rr-src2-posture-v7-approved-1 — the security posture statement approved after review

- **Date:** 2026-12-12
- **Decided by:** operator
- **Status:** in force
- **Question:** Is the security posture statement, redrafted after the second local round and the pull-request review, approved, and how should rr-sweep-picks-1's Why read?
- **Decision:** The security posture statement is approved by name at its committed text, replacing the earlier approved text. rr-sweep-picks-1's Why drops its class rules: it says that the picks took the sweep's recommendation tier by tier, and that the ground on which each accepted item is accepted is its row in the statement.
- **Why:** none recorded beyond the approval.
- **Supersedes:** rr-src2-posture-v6-approved-1, for the statement's text; rr-src2-round1-triage-1, for rr-sweep-picks-1's Why

### rr-935-review1-triage-1 — the pull-request review's triage

- **Date:** 2026-12-12
- **Decided by:** arbiter (the triage); the redrafted statement is the operator's to approve, under its own id
- **Status:** in force
- **Question:** The second local round and the pull-request review found rows of the security posture statement narrower or wider than their items, an intro count the items contradict, re-sweep steps that never re-check the items ruled fixed first, and class rules in rr-sweep-picks-1's Why that do not cover every accepted row. What changes?
- **Decision:** The statement is redrafted to the items' own words: the rows that left out an effect or a condition, three rows that shared one generic reason, the section intros, and the re-sweep steps, which now drop any listed item that is no longer open and re-check the items ruled fixed first and the `cookie` advisory. No item is added or removed. The follow-ups paragraph and the PRD pointer land in the same pull request as approved. Findings that a second read against the items did not support are left as they are.
- **Why:** The statement says of itself that a row says no more than its item's own text. A re-sweep that cannot see an unfixed item ruled fixed first would let the repository go public with one.
- **Supersedes:** none

### rr-src2-posture-v6-approved-1 — the redrafted security posture statement approved

- **Date:** 2026-12-12
- **Decided by:** operator
- **Status:** partly superseded by rr-src2-posture-v7-approved-1
- **Question:** Is the security posture statement, redrafted after the local review round, approved, and is the follow-ups paragraph naming it approved as worded?
- **Decision:** The security posture statement is approved by name at its committed text, replacing the earlier approved text; the follow-ups paragraph is approved as worded.
- **Why:** none recorded beyond the approval.
- **Supersedes:** rr-src2-posture-approved-1, for the statement's text and the follow-ups sentence

### rr-src2-round1-triage-1 — the SRC-2 local round's triage

- **Date:** 2026-12-12
- **Decided by:** arbiter (the triage); the redrafted texts are the operator's to approve, under their own id
- **Status:** partly superseded by rr-src2-posture-v7-approved-1
- **Question:** The local review round found R23's durable half named as open in the security posture statement, rows wider or narrower than their items, and rr-sweep-picks-1's fault exception paraphrased wider than the pick. What changes?
- **Decision:** R23's durable half leaves the statement and the follow-ups paragraph's open list. rr-sweep-picks-1's Why names only the case fixed first. The rows the round found wider or narrower than their items are redrafted to the items' own words. `owed/release-readiness/t11/10` stays accepted.
- **Why:** R23's durable half closed with #796, as `docs/prds/repo-correctness-hardening.md` records. The pick accepted `owed/release-readiness/t11/10` and fixed `owed/release-readiness/t11/09` first.
- **Supersedes:** rr-src2-list2-picks-1, for R23's durable half only

### rr-src2-posture-approved-1 — the security posture statement and its pointers approved

- **Date:** 2026-12-12
- **Decided by:** operator
- **Status:** in force
- **Question:** Is the security posture statement's text approved, and are the PRD SRC-2 pointer to it and the follow-ups sentence naming it approved as worded?
- **Decision:** The security posture statement is approved by name at its committed text, and the PRD SRC-2 pointer and the follow-ups sentence are approved as worded.
- **Why:** none recorded beyond the approval.
- **Supersedes:** none

### rr-src2-list2-picks-1 — the SRC-2 sweep's unpicked items

- **Date:** 2026-12-12
- **Decided by:** operator
- **Status:** in force
- **Question:** The SRC-2 sweep of `main` at `9f12269152ee` found items outside denial of service and address disclosure with no pick: four filed since the last sweep, one reclassed, one the arbiter classed as security, five open dependency alerts, and two items the follow-ups list asks to be named. Fix each before the source gate, or accept and name it?
- **Decision:** `owed/release-readiness/t13/111`, `t9/110`, `t9/41` (beside `future/0131`) and `t13/154` are accepted and named; `t13/121` is accepted at the source gate and still blocks the next release build; `t9/111` joins the Windows items fixed before the first signed Windows binary; the `cookie` advisory is fixed before the source gate by a lockfile bump; the `rsa` advisory's acceptance of 2026-10-12, recorded in `deny.toml` and the follow-ups advisory table, covers all four of its alerts and is named once; R23's durable half is accepted and named, and N6 is named as a governance gap. The Windows items' Blocking line is approved as worded: "**The first signed Windows binary** (rr-sweep-picks-1): fixed before it ships; accepted at the source gate (PRD SRC-2) and named in `docs/security-posture.md`." `t9/111`'s line cites this ruling in place of rr-sweep-picks-1, as the ruling that made its pick. Two repository surfaces the sweep could not read are checked by the operator before the flip.
- **Why:** The picks follow rr-sweep-picks-1's picks for items of the same class.
- **Supersedes:** none

### rr-go-public-picks-2 — the last go-public picks

- **Date:** 2026-12-11
- **Decided by:** operator; the three texts were drafted by the arbiter and approved by name
- **Status:** partly superseded by rr-src6-sentence-1
- **Question:** For the source gate: do owed t9/94 and future/0305 block the flip; what happens to the repository's non-main branches before it; does the follow-ups fleet item's sentence count as REL-3's written never-approve rule; and what do the accepted-risk lines for REL-10 and SRC-6 and CONTRIBUTING's line say?
- **Decision:** Owed t9/94 and future/0305 do not block the flip. Each non-main branch is reviewed one by one before the flip, for anything worth keeping and as a check that pull requests and history are fine; each branch's fate is the operator's own pick, and there is no bulk delete. The follow-ups fleet item's sentence (a fork's run is never approved while a self-hosted label exists) is REL-3's written never-approve rule, and `docs/build/agent-workflow.md` gains one line saying so. The texts, landed verbatim: REL-10, "Accepted risk: the founder's personal email appears in .mailmap and as author on about 495 early commits. History is not rewritten, because evidence records pin commits that must stay ancestors."; SRC-6, "Accepted risk: old commits contain home-directory paths and machine names. The current tree is scrubbed; history is not rewritten, for the same reason."; CONTRIBUTING, "Outside pull requests are not accepted yet. Issues are welcome: open one to report a bug or suggest a change. To report a security problem, use GitHub's private vulnerability reporting."
- **Why:** The operator gave no reason of their own beyond the branch review's purpose stated above.
- **Supersedes:** none

### rr-go-public-picks-1 — future/0325 is a release gate only

- **Date:** 2026-12-11
- **Decided by:** operator
- **Status:** in force
- **Question:** Does `future/0325` block the source gate, or only the first release?
- **Decision:** Only the first release.
- **Why:** none recorded beyond the pick.
- **Supersedes:** none (for `future/0325`, rr-sweep-picks-1's fix-before-the-flip pick)

### rr-sweep-picks-1 — the security sweep's picks

- **Date:** 2026-11-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The security sweep of `main` at `8943b618235b` found 80 open items whose worst effect is outside denial of service and address disclosure, grouped in five tiers by gravity. Fix each before the source gate, or accept and name it in the security posture statement?
- **Decision:** Nine are fixed before the source gate. Eight Windows items are accepted at the source gate and fixed before the first signed Windows binary. The other 63 are accepted and named in the security posture statement.
- **Why:** The picks took the sweep's recommendation tier by tier. The ground on which each accepted item is accepted is its row in `docs/security-posture.md`.
- **Supersedes:** none
