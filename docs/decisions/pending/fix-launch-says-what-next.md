| Id | Date | Decision |
|---|---|---|
| rr-operator-3280 | 2026-12-28 | Operator: the words of Setup and of a failed launch are approved, and both changes are built, each as a PR of its own. [§](#rr-operator-3280--the-words-of-setup-and-of-a-failed-launch) |
| rr-operator-3292 | 2026-12-28 | Operator: the changelog says that the app now shows why a launch failed. [§](#rr-operator-3292--the-hidden-reason-of-a-failed-launch) |
| rr-operator-3316-1 | 2026-12-28 | Operator: two new sentences about a launch, and the changelog entry of this change, are approved. [§](#rr-operator-3316-1--two-sentences-about-a-launch) |

### rr-operator-3280 — the words of Setup and of a failed launch

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** After an installation, Setup does not say what is missing, and a failed launch does not say what to do next. Are the new words right, and may both be built?
- **Decision:** Yes to both, without a mention of the user guide. The Setup change does not merge before Pi and OpenCode have answered in a test. Not part of it: a button that destroys the sandbox of a failed launch.
- **Why:** What was shown: each old sentence beside the new one, and what a new user meets in the first five minutes.
- **Supersedes:** none

### rr-operator-3292 — the hidden reason of a failed launch

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The app has never shown why a launch failed: it set the message and cleared it in the same moment. May the fix go into the change of the launch's words, with a sentence of its own in the changelog?
- **Decision:** Yes.
- **Why:** What was shown: without the fix nobody would see the new words.
- **Supersedes:** none

### rr-operator-3316-1 — two sentences about a launch

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The local reviews found states in which an approved sentence is not true: the last output of a failed setup step is its error output only, and a first launch may download nothing. The changelog entry said that every failed launch names a sandbox. Are the new sentences and the new entry right?
- **Decision:** Yes to all three, letter for letter.
- **Why:** What was shown: each old sentence beside the new one, and the state in which it is read.
- **Supersedes:** none
