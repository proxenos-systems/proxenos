| Id | Date | Decision |
|---|---|---|
| rr-908-review1-triage-1 | 2026-12-08 | Operator: on the first PR review of the daemon test rig's discovery-wait fix, six findings are declined with no code change, and the one text finding (more e2e files spawn proxd without a reap) goes into owed t13/123 in the PR's last docs commit; no delta review. [§](#rr-908-review1-triage-1--six-findings-declined-and-one-text-fix) |

### rr-908-review1-triage-1 — six findings declined, and one text fix

- **Date:** 2026-12-08
- **Decided by:** operator
- **Status:** in force
- **Question:** The PR-open review of the rig's discovery-wait fix found seven things. Which change the code, and which do not?
- **Decision:** No code changes. Six findings are declined, each with a reply on the PR.
  - Serialising the base-image unpack tests treats a symptom: the PR claims only the cap on parallel unpacks and the no-leak fix, and the 30 s budget stays.
  - restart's unbounded wait for the old proxd predates the PR and is stated as a residual in t13/122.
  - The stale fields after a failed restart: every caller ends the test on that error.
  - The exit-before-file label can be wrong only within one 50 ms poll, and the exit status is printed either way.
  - The pin's pid check can only fail spuriously, never pass a broken attach.
  - The copied polling loop: merging the loops is t13/123's candidate fix.

  The text finding, that t13/123 missed other e2e files that spawn proxd and do not reap it on a failure, is fixed in t13/123's text.
- **Why:** The operator accepted the arbiter's recommendations and gave no reasons of their own. The reasons on record are the replies above: each declined finding either predates the PR, cannot pass a broken attach, or belongs to an owed item. A text fix earns no delta review.
- **Supersedes:** none
