| Id | Date | Decision |
|---|---|---|
| rr-ledger-exception-1 | 2026-12-17 | Spent. Arbiter: one exception to rules 3, 6 and 7 of `rulings.md`, for this change only, so that the public ledger resolves what the docs cite. Merged rows gain a missing section and its link, in the fragment that holds them; the section of rr-coord-roles-backup-1 goes from in force to spent; and seven rows of 2026-11-15, which the build's pull request should have carried, come late. No decision changes. |
| rr-ledger-rows-table-1 | 2026-12-17 | Spent. Arbiter: of the 34 merged ledger rows that had neither a section nor a row-only marker, 20 are marked spent and 14 gain a section. rr-coord-roles-backup-1 is marked spent too, since its design is on main. No decision changes. |
| rr-ledger-marks-table-2 | 2026-12-17 | Spent. Arbiter: of the 69 unfilled reference marks in the coordinator-roles design, 68 are filled. The last stood in a sentence that claimed a ruling where the public row, rr-compose-q9-1, records only an input, so that sentence is reworded and cites the row. Seven rulings of 2026-11-15 that the design rests on had no public row, and their rows come with this change (rr-ledger-exception-1). The sentence that named the marks changes too, the close section gains a dated note, and no other word of the design changes. |
| rr-ledger-marks-kickoff-1 | 2026-12-17 | Partly superseded by rr-ledger-marks-table-2. Arbiter: the plan for the docs change ahead of the public repository: a mark is matched from the public ledger first and cut when nothing public fits; a merged ledger row may gain its missing section and link; the marks land first, in their own pull request if the ledger rows are late. |
| rr-coord-p1-phone-lines-1 | 2026-11-15 | Operator: the phone lines in the stage table of coordinator-roles part 1 (the rule for mesh members with no capability key) stay proposed; their final wording comes back for approval. [§](#rr-coord-p1-phone-lines-1--the-stage-tables-phone-lines-stay-proposed) |
| rr-coord-p1-reason-render-1 | 2026-11-15 | Operator: the one new close reason for a missing capability key is written in two ways, one for each end that can lack the key. [§](#rr-coord-p1-reason-render-1--one-close-reason-with-two-renderings) |
| rr-coord-p1-approve-1 | 2026-11-15 | Operator: approved by name the three normative texts of coordinator-roles part 1 (the invariant, the rule-file headline and the ADR 0020 amendment), with choice C's brackets left open. [§](#rr-coord-p1-approve-1--the-three-normative-texts-are-approved-by-name) |
| rr-coord-p1-adr0015-1 | 2026-11-15 | Operator: the changed return types of the mesh transport's accept and dial need no amendment by name, neither in the spike's design note nor in ADR 0015; both stay as records. [§](#rr-coord-p1-adr0015-1--the-changed-transport-signatures-need-no-amendment-by-name) |
| rr-coord-p1-j-1 | 2026-11-15 | Operator: choice J of coordinator-roles part 1 is J1: an outgoing connection is returned in a form that cannot be used until registration says yes. [§](#rr-coord-p1-j-1--an-outgoing-connection-is-unusable-until-registered) |
| rr-coord-p1-i-1 | 2026-11-15 | Operator: choice I of coordinator-roles part 1 is I1: a seat serves a new request only with a proof of admission made from the member list installed at that moment. [§](#rr-coord-p1-i-1--each-new-request-needs-a-fresh-proof-of-admission) |
| rr-coord-p1-h-1 | 2026-11-15 | Operator: choice H of coordinator-roles part 1 is H1: an accepted incoming connection stays an unusable candidate until registration says yes. [§](#rr-coord-p1-h-1--an-accepted-connection-is-a-candidate-until-registered) |

### rr-coord-p1-phone-lines-1 — the stage table's phone lines stay proposed

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The stage table of coordinator-roles part 1 (the rule for mesh members with no capability key) holds lines for the phone's screen. They are not among the three texts approved by name. Do they stay proposed?
- **Decision:** Yes, until choice C is made. The phone compose design writes the final wording, and that wording comes back to the operator.
- **Why:** The last stage's line depends on choice C, and it still has to say what registration and service admission do.
- **Supersedes:** none

### rr-coord-p1-reason-render-1 — one close reason with two renderings

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The new close reason for a missing capability key can be true of either end of a connection. Is it written in two ways, although a reason string is permanent once it ships?
- **Decision:** Yes: one reason, with a field for the end that lacks the key, and so two strings. No close code, wire field or table row is added.
- **Why:** When a seat that lost its own key closes a connection, its peer still has one, so a reason that named the peer would be false.
- **Supersedes:** none

### rr-coord-p1-approve-1 — the three normative texts are approved by name

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Are the three proposed normative texts of coordinator-roles part 1 approved as written: the invariant, the rule-file headline and the amendment to ADR 0020?
- **Decision:** Yes, all three, with choice C's brackets left open. The approval starts no build, and the texts enter their files at the build's fourth milestone, not before.
- **Why:** The outside review of the plan had come back clear, and choice C waited for a report still to come.
- **Supersedes:** none

### rr-coord-p1-adr0015-1 — the changed transport signatures need no amendment by name

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Two of part 1's picks change what the mesh transport's accept and dial return. The spike's design note prints the old signatures, and ADR 0015 records graduation without any. Does either need an amendment by name?
- **Decision:** No. Both stay as records.
- **Why:** The operator accepted the recommendation; production already differed from the spike's note, and ADR 0015 records no signature.
- **Supersedes:** none

### rr-coord-p1-j-1 — an outgoing connection is unusable until registered

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** An outgoing connection could be used before its registration was answered. Which proposed answer is taken?
- **Decision:** J1: the dial returns a candidate, and only a positive registration turns it into a connection that can be used. A pick among proposed options, not an approval of the plan's text.
- **Why:** The direction of rr-coord-p1-failclosed-1: a step that someone forgets must leave the connection unusable.
- **Supersedes:** none

### rr-coord-p1-i-1 — each new request needs a fresh proof of admission

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Until the sweep closes an old connection, a new request on it could still be served under the old member list. Which proposed answer is taken?
- **Decision:** I1: where a seat starts to serve a request, it must hold a proof of admission, which can be made only from the installed member list. A pick among proposed options, not an approval of the plan's text.
- **Why:** The direction of rr-coord-p1-failclosed-1: a service site that skips the question cannot serve.
- **Supersedes:** none

### rr-coord-p1-h-1 — an accepted connection is a candidate until registered

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** After a change of the member list, a connection that finished its handshake under the old list could start serving before registration checked it again. Which proposed answer is taken?
- **Decision:** H1: accepting returns a candidate, and only a positive registration turns it into a connection that can be used. A pick among proposed options, not an approval of the plan's text.
- **Why:** The direction of rr-coord-p1-failclosed-1: a step that someone forgets must leave the connection unusable.
- **Supersedes:** none
