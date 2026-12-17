| Id | Date | Decision |
|---|---|---|
| rr-home-path-accepted-1 | 2026-12-16 | Operator: the development Mac's home directory path stays in the files already on `main`, as an accepted residual. New commits still carry no such path. [§](#rr-home-path-accepted-1--the-home-path-already-on-main-is-accepted) |
| rr-review-round-skill-ride-1 | 2026-12-16 | Spent. Operator: the queued change that lets a session start the review-round skill itself rides with the next docs or tooling PR, not one of its own. |

### rr-home-path-accepted-1 — the home path already on main is accepted

- **Date:** 2026-12-16
- **Decided by:** operator; the arbiter set the limits in the last two sentences of the Decision
- **Status:** in force
- **Question:** Owed t9/93 left two ends open for the development Mac's home directory path in committed files: accept it as it is, or revise the records that hold it. Which one, before the repository goes public?
- **Decision:** Accept it as it is, stated as a residual beside the SRC-6 accepted-risk line in `docs/release-engineering-followups.md`. The pick covers that one path only: other home and scratch paths are read by SRC-4's go-public disclosure scan. rr-home-path-owed-1's rule stands: a new commit carries no absolute home or scratch path.
- **Why:** the path shows a name that is already public, the folder the work sits in, this repository's name, and that development is mostly on a Mac.
- **Supersedes:** none
