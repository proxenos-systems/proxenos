| Id | Date | Decision |
|---|---|---|
| rr-parser-by-name-1 | 2026-12-21 | Operator: a change to what a hand-written parser, reader or scanner matches is put to the operator by name, as its own question, before it becomes planned work; asked that way, the one-condition fix of owed/release-readiness/t9/146 in the disclosure scan is approved. [§](#rr-parser-by-name-1--a-hand-written-parser-change-is-its-own-question) |
| rr-app-cap-cache-5 | 2026-12-21 | Operator: the app's retry for a revoked cached capability is dropped; owed/release-readiness/t13/09 is Accepted and leaves the release gate. [§](#rr-app-cap-cache-5--the-apps-revoked-capability-retry-is-dropped) |

### rr-parser-by-name-1 — a hand-written parser change is its own question

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** The disclosure scan's `tracked-path` rule passes a line that holds a path into the Claude folder that is not repository-relative, beside a tracked one that is (owed/release-readiness/t9/146). Is the scanner's matching widened to catch it, and how is such a change raised?
- **Decision:** From now on, a change to what a hand-written parser, reader or scanner matches goes to the operator as its own question that says so, before it becomes a proposed session, a kickoff or a plan. For t9/146 the change was asked that way and approved: the rule also requires that every Claude-folder path on the line was read, by comparing two counts. No other matching changes.
- **Why:** Hand-written matching is never complete, so widening it tends to lead to the next gap, and this change had first reached a planned lane without the operator seeing that it was a parser change. Here the fix is one condition with no new pattern, and describing the gap exactly had cost more than closing it.
- **Supersedes:** none

### rr-app-cap-cache-5 — the app's revoked-capability retry is dropped

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** owed/release-readiness/t13/09 said that a failed recipe launch leaves the app unable to destroy a sandbox. Reading the code showed that it does not; only a revoke of the session's own owner capability does. Is the small fix, already written, kept or dropped, and what becomes of the item?
- **Decision:** The fix is dropped. The item's text is corrected, the item is Accepted, and it leaves the release gate.
- **Why:** The app never sends that revoke; it takes a deliberate one from the command-line client or another IPC client, and a reconnect clears the state. The retry would add code for a case that rare.
- **Supersedes:** rr-owed-gates-1117-1 (in part: t13/09's Gate RELEASE)
