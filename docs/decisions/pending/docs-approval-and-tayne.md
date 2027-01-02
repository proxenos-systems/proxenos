| Id | Date | Decision |
|---|---|---|
| rr-operator-3898 | 2027-01-02 | Operator: an ejected pull request that is still approved at its head may be enqueued again after the error was read, if the cause is a flaky test or plainly outside the pull request; each flaky test gets a tracker item for the maintainer to acknowledge; an entry taken out for a confirmed runner outage may go back too (replaces that part of rr-queue-triage-3). [§](#rr-operator-3898--enqueueing-an-ejected-pull-request-again) |
| rr-operator-3841 | 2027-01-01 | Operator: every pull request into `main` needs the maintainer's approval on GitHub, which is the go to merge that diff and replaces the merge word. [§](#rr-operator-3841--the-maintainers-approval-is-the-go-to-merge) |

### rr-operator-3898 — enqueueing an ejected pull request again

- **Date:** 2027-01-02
- **Decided by:** operator
- **Status:** in force
- **Question:** The merge queue ejected a pull request. Another enqueue needed a new go from the maintainer. When may it be enqueued again without one?
- **Decision:** It is allowed if the pull request is still approved at that head, the error of the failed run was read, and its cause is a flaky test or is plain and lies outside the pull request. A flaky test is recorded in the tracker, one item for each test, for the maintainer to acknowledge. With any other cause it needs a new go from the maintainer. An entry that was taken out of the queue because of a runner outage may go back too, if the pull request is still approved at that head and the outage was confirmed.
- **Why:** A failure that the pull request did not cause does not hold it back, and the tracker item keeps a flaky test in the maintainer's sight.
- **Supersedes:** rr-queue-triage-3 (in part: fresh merge words after an outage dequeue)

### rr-operator-3841 — the maintainer's approval is the go to merge

- **Date:** 2027-01-01
- **Decided by:** operator
- **Status:** in force
- **Question:** Agent sessions get a GitHub account of their own (rr-operator-3486). How does a pull request get the maintainer's yes from then on?
- **Decision:** Every pull request into `main` needs the approval of the maintainer on GitHub, required from the code owner, and that approval is the go to merge that diff. It replaces the merge word that the maintainer typed to a session. A push that changes the diff cancels it. Only the maintainer can merge without one.
- **Why:** With an account of their own the agents cannot give the approval, and their write access never counts as it.
- **Supersedes:** none
