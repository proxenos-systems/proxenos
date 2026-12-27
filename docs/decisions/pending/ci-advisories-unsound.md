| Id | Date | Decision |
|---|---|---|
| rr-operator-advisory-scan-1 | 2026-12-27 | Operator: the daily advisory check reports every unsound and every unmaintained crate, also one that comes in through another crate, and the row of owed `release-readiness/t9/175` leaves the security posture statement. [§](#rr-operator-advisory-scan-1--the-daily-advisory-check-reports-every-unsound-crate) |
| rr-operator-advisory-close-1 | 2026-12-27 | Operator: owed `release-readiness/t9/175` closes as Fixed with no automatic check that guards its settings; the item says that a test is possible, that none is built, and that a later edit could undo the fix unseen. [§](#rr-operator-advisory-close-1--t9175-closes-without-an-automatic-check) |
| rr-posture-t9-180-1 | 2026-12-27 | Operator: the security posture statement gets a row for owed `release-readiness/t9/180`: the daily advisory check does not report an advisory until it has a number. [§](#rr-posture-t9-180-1--a-row-for-advisories-that-have-no-number-yet) |
| rr-operator-advisory-release-1 | 2026-12-27 | Operator: before the first release, the release workflow checks the four locks for advisories before it builds, and the release guide gets a step by hand for advisories without a number; the daily check stays as it is. [§](#rr-operator-advisory-release-1--advisories-are-checked-before-each-release) |
| rr-279-answer-1 | 2026-12-27 | Operator: the advisory check before a release also runs `bun audit` on the app's lockfile, and the security posture statement gets a row for owed `release-readiness/t9/181`. [§](#rr-279-answer-1--the-check-before-a-release-covers-the-apps-web-part) |

### rr-operator-advisory-scan-1 — the daily advisory check reports every unsound crate

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** In the root and `ee/` lockfiles the check reported an unsound crate only when a workspace names that crate itself. Does it report the others too, in all four configurations, and does the row about this gap leave the security posture statement?
- **Decision:** Yes to both. `unsound` and `unmaintained` are "all" in the four `deny.toml` files, and `yanked` is "deny" in `ee/` as it is in the others. The row of `release-readiness/t9/176` stays.
- **Why:** The operator gave no reason. The reasons shown: every such crate is heard of, at the price of more red mornings, each needing a fix or a written acceptance; and a newer cargo-deny would stop reporting unmaintained crates that come in through others.
- **Supersedes:** none

### rr-operator-advisory-close-1 — t9/175 closes without an automatic check

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The fix of t9/175 is settings in the four `deny.toml` files. If one that covers unsound crates is taken out later, the daily check no longer reports those that come in through another crate, and nothing notices. A test with made-up advisories is possible and none is built, and the tracker then keeps an item open until the test is written. Does t9/175 close without it?
- **Decision:** Yes, with those words in the item.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: somebody would have to take a line out of one of four short files, and the reason for it stands beside it.
- **Supersedes:** none

### rr-posture-t9-180-1 — a row for advisories that have no number yet

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The row of `release-readiness/t9/175` leaves the security posture statement with its fix. The daily advisory check still does not report an advisory that RustSec has added without a number (`release-readiness/t9/180`). Does the statement name that gap?
- **Decision:** Yes. The operator approved the words of the row. When the step before a release exists, the row says so or goes; the operator sees that text.
- **Why:** The operator gave no reason. The reason shown with the question: without this row the statement would say nothing about what the check still misses.
- **Supersedes:** none

### rr-operator-advisory-release-1 — advisories are checked before each release

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** Should a check fail on an advisory that RustSec has added without a number? The release workflow checks no advisories at all, with or without one.
- **Decision:** The usual check of all four locks becomes the first job of the release workflow, and every build waits for it. The release guide gets a step by hand for advisories without a number. The daily check stays as it is. This is a condition of the first release. The new job and the text of the guide come to the operator by name when they are written.
- **Why:** The operator gave no reason. The reasons shown with the question: most advisories get their number within hours, a red on a made-up number cannot be accepted in writing, and the day of a release is when a miss counts.
- **Supersedes:** none

### rr-279-answer-1 — the check before a release covers the app's web part

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The review of #1122 found two gaps. rr-operator-advisory-release-1 names four lockfiles, but the daily lane also runs `bun audit` on the packages of the app's screens, which a release ships. And the security posture statement does not say that the release workflow has no advisory check yet. Does the check before a release run `bun audit` too, and does the statement get a row for `release-readiness/t9/181`?
- **Decision:** Yes to both; this adds to rr-operator-advisory-release-1, which otherwise stands. The operator approved the words of the row and of the item. The change of the release workflow comes as a PR of its own.
- **Why:** The operator gave no reason. The reasons shown with the question: a release ships the packages of the app's screens too, and the statement named the gaps of the daily check but not that the release workflow has none. The price shown: an advisory in such a package can hold up a release until it is fixed or accepted in writing.
- **Supersedes:** none
