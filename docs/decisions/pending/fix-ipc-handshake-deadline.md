| Id | Date | Decision |
|---|---|---|
| rr-887-scope-sentence-1 | 2026-11-28 | Operator: T13za's scope sentence is replaced by a sentence approved by name: in the pin a forwarder drops each stalled dialer's later datagrams, and the pin shows a stalled handshake ended and its slot freed before the idle timeout would, not each slot freed. [§](#rr-887-scope-sentence-1--t13zas-scope-sentence) |
| rr-887-assert-message-1 | 2026-11-28 | Operator: the pin's `started` assert's failure message is reworded to what it counts, and the proof runs are made again at that commit so the saved transcripts match the code; the arbiter: the same claim is corrected in the pin's doc comment, the counts' comment and the patience message. [§](#rr-887-assert-message-1--the-pins-started-count-message-and-its-proof-runs) |
| rr-arb228-answered-1 | 2026-11-28 | Operator: on #887's first delta review, the pin's two asserts stay and its claim is corrected; the outside-distribution list does not change in this PR; of the two audit-crate findings, the index-pairing assert goes to #867 and the exact line-count assert stays. [§](#rr-arb228-answered-1--the-first-delta-reviews-open-findings) |
| rr-887-delta1-triage-2 | 2026-11-28 | Spent. Arbiter: on #887's first delta review, the pin's comment no longer says its two counts show every handshake slot was held, since they do not show the table full at any one moment; the asserts stay, the cited runs stand, and the record's three files come in the PR's last commit as planned. |
| rr-arb227-answered-1 | 2026-11-28 | Operator: on #887's first review, no handshake-slot warning is built in this PR and owed t13/109 gains a sentence saying a fix must make a fully held seat visible at the default log level; the test-only deadline field stays and the rebind assertion that cannot fail is removed. [§](#rr-arb227-answered-1--the-first-reviews-warning-and-test-field-findings) |
| rr-887-review1-triage-1 | 2026-11-28 | Spent. Arbiter: on #887's first review, the pin gains test-only counts of the handshakes started and of those the deadline ended; the missing splice citation and the missing ledger row are answered by the PR's planned last commit; the warning finding and the test-field findings went to the operator. |
| rr-handshake-deadline-round1-1 | 2026-11-27 | Spent. Arbiter: the local review round over #887's first three commits found no correctness defect; one review-fix commit checks the four other dial bounds against the deadline, says the connection's release on expiry is read from the library's source and not pinned by a test, and stops the test's forwarder at its first receive error; three findings are not changed, and there is no second round. |
| rr-handshake-slots-owed-1 | 2026-11-27 | Operator: the limit the handshake deadline leaves is its own owed item, t13/109, blocking the first distribution outside the PBC, with its line on the outside-distribution list. [§](#rr-handshake-slots-owed-1--the-limit-the-handshake-deadline-leaves-is-its-own-owed-item) |
| rr-handshake-deadline-rule-1 | 2026-11-27 | Arbiter: the inbound handshake deadline is 30 s on a stated reason, not a measurement (it equals proxenos-mesh's dial bound), with a compile-time check in proxenos-mesh if one line holds it; the pinning test fills every slot with stalled dialers and asserts only the honest dial's patience. [§](#rr-handshake-deadline-rule-1--the-handshake-deadlines-basis-and-its-test) |
| rr-arb217-answered-1 | 2026-11-27 | Operator: the missing inbound handshake deadline found in PR #867's review is fixed in its own PR against main, with a test and a splice, under an owed item that blocks the first distribution outside the PBC and that PR closes; #867 takes the fix by merging main. [§](#rr-arb217-answered-1--the-missing-handshake-deadline-is-fixed-in-its-own-pr) |

### rr-arb217-answered-1 — the missing handshake deadline is fixed in its own PR

- **Date:** 2026-11-27
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** PR #867's security review found that an inbound mesh handshake has no deadline, outside #867's scope. Is it fixed in #867, or on its own, and what does it block?
- **Decision:** It is fixed in its own PR against main: a deadline on each inbound handshake, with a test and a splice. Its owed item blocks the first distribution outside the PBC and is closed by that PR; #867 takes the fix by merging main.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: the fix reaches main without waiting for #867, and #867's scope stays what it is.
- **Supersedes:** none

### rr-handshake-deadline-rule-1 — the handshake deadline's basis and its test

- **Date:** 2026-11-27
- **Decided by:** arbiter
- **Status:** in force
- **Question:** For owed t13/108's fix, is a 30 s deadline on each inbound mesh handshake, equal to proxenos-mesh's dial bound, an acceptable basis without a measurement, and may the pinning test stall handshakes through a forwarder that passes only a dialer's first datagram?
- **Decision:** Yes to both. The constant's doc states the reason, says it is a reason and not a measurement, names the dial bound and states that the deadline bounds how long one handshake holds a slot, not how many a peer opens; proxenos-mesh holds a one-line compile-time check that its dial bound is not above it if the constant can be made public for it. The test uses the real clock and a test-only short deadline, takes its slot count from `MAX_INFLIGHT_HANDSHAKES`, and asserts one time bound, the honest dial's patience, well under the QUIC idle timeout; a rebind keeps the production value. No text describes a peer that keeps a handshake alive.
- **Why:** an honest dial under the dial bound has given up by the deadline, so the value cannot refuse one; the forwarder's peer goes silent after its first datagram, which is not a recipe.
- **Supersedes:** none

### rr-handshake-slots-owed-1 — the limit the handshake deadline leaves is its own owed item

- **Date:** 2026-11-27
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** Owed t13/108's deadline bounds how long one inbound mesh handshake holds a slot, not how many handshakes a peer opens. Where is that remaining limit recorded, and does it gate a release?
- **Decision:** t13/108 closes Fixed for what it names. The remaining limit is a new owed item, t13/109, filed in the same PR, blocking the first distribution outside the PBC, and it has its own line, DIST-17, on the release-readiness list of what must hold before outside distribution.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: the deadline bounds one handshake's hold on a slot, which is what t13/108 names; the limit it leaves is a different gap, with its own fix to size.
- **Supersedes:** none

### rr-arb227-answered-1 — the first review's warning and test-field findings

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the options recommended to them
- **Status:** in force
- **Question:** PR #887's first review asked for a warning when a seat's inbound handshake slots are all held, and found the rebind test's deadline assertion could not fail while the test-only deadline could be a plain field. Is the warning built in this PR, and which form does the test take?
- **Decision:** No warning is built in this PR; owed t13/109 gains the sentence "Whatever fix is chosen, a seat whose inbound handshake slots are all held says so at the default log level." The test-only deadline stays a `cfg(test)` field, and the rebind assertion that cannot fail is removed, with a comment that the production deadline is the constant by construction.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: a warning built now may be reshaped by t13/109's fix, and the plan keeps new mechanisms out of this fix; a production build reads the constant and holds no deadline value anything could change.
- **Supersedes:** none

### rr-arb228-answered-1 — the first delta review's open findings

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the options recommended to them
- **Status:** in force
- **Question:** PR #887's first delta review found that the pin's comment claimed more than its two asserts show, that the outside-distribution list skips a number, and two asserts in the audit crate that came in with main: one pairs two tables by index, one counts captured log lines exactly. Is the pin's claim corrected or a stronger assert added, and what happens to the other three?
- **Decision:** The pin's two asserts stay and the claim is corrected. The outside-distribution list does not change in this PR. Of the two audit-crate findings, the index-pairing assert goes to #867, and the exact line-count assert stays.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them: the test still fails with the deadline removed and with a stall that takes no slot; the list's number is held by a line that lands with the next docs change; that crate's record is rebuilt in #867 anyway, and the count assert fails loudly on a change someone is making.
- **Supersedes:** none

### rr-887-assert-message-1 — the pin's started-count message and its proof runs

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** The pin's `started` assert's failure message said every slot was taken before the honest handshake started, which the count does not show. Is the message reworded, and are the proof runs made again?
- **Decision:** The `started` assert's failure message is reworded to what it counts, and the proof runs are made again at that commit so the saved transcripts match the code. As the arbiter's part, the same claim is corrected in the pin's doc comment, the counts' comment and the patience message.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: the saved proof then matches the code.
- **Supersedes:** none

### rr-887-scope-sentence-1 — T13za's scope sentence

- **Date:** 2026-11-28
- **Decided by:** operator, approving the sentence by name
- **Status:** in force
- **Question:** The record check found that T13za's scope sentence said the pin's dialers go silent and that the pin shows each slot freed by the deadline. What does the sentence say instead?
- **Decision:** "Scope: in the pin a forwarder passes each stalled dialer's first datagram and drops the rest, so the server sees a peer that goes silent; the pin shows the deadline ending a stalled handshake and freeing its slot before the idle timeout would, not a peer that keeps a handshake alive. The deadline bounds the handshake by the clock alone."
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: a forwarder drops the later datagrams, and the pin shows one stalled handshake ended, not each slot freed.
- **Supersedes:** none
