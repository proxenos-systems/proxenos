| Id | Date | Decision |
|---|---|---|
| rr-coord-roles-scope-1 | 2026-12-16 | Operator: milestones 1 and 2 of coordinator roles part 1 are merged, in #864, before the repository goes public; milestone 3 and the grant-side check follow in a second pull request, before any outside tester gets a build. [§](#rr-coord-roles-scope-1--what-of-coordinator-roles-part-1-comes-before-the-public-repository) |
| rr-coord-roles-gate-1 | 2026-12-16 | Operator: coordinator roles part 1 is a formal condition before anyone outside the company gets a build, as DIST-18. [§](#rr-coord-roles-gate-1--coordinator-roles-part-1-gates-outside-testers) |
| rr-src6-sentence-1 | 2026-12-16 | Operator: SRC-6's accepted-risk line says that the current tree is scrubbed except for the home paths named below it. [§](#rr-src6-sentence-1--the-src-6-line-names-its-exception) |
| rr-home-path-accepted-1 | 2026-12-16 | Operator: the development Mac's home directory path stays in the files already on `main`, as an accepted residual. New commits still carry no such path. [§](#rr-home-path-accepted-1--the-home-path-already-on-main-is-accepted) |
| rr-review-round-skill-ride-1 | 2026-12-16 | Spent. Operator: the queued change that lets a session start the review-round skill itself rides with the next docs or tooling PR, not one of its own. |

### rr-coord-roles-scope-1 — what of coordinator roles part 1 comes before the public repository

- **Date:** 2026-12-16
- **Decided by:** operator
- **Status:** in force
- **Question:** How much of coordinator roles part 1 must be merged before the repository goes public?
- **Decision:** Milestones 1 and 2, in #864. Milestone 3 and the grant-side check follow in a second pull request, before any outside tester gets a build.
- **Why:** the operator gave no reason of their own. The arbiter's, put with the question: after the first two milestones a member with no key can start nothing new on another seat that runs the build, and the rest makes a seat restrain itself.
- **Supersedes:** rr-coord-roles-gate-1 (in part: that #864 does not gate the repository going public, and that the gate on outside testers names #864 and not the whole of part 1)

### rr-coord-roles-gate-1 — coordinator roles part 1 gates outside testers

- **Date:** 2026-12-16
- **Decided by:** operator
- **Status:** partly superseded by rr-coord-roles-scope-1
- **Question:** Is coordinator roles part 1 a formal condition before anyone outside the company gets a build?
- **Decision:** Yes, as DIST-18. It does not gate internal testing. As first decided, the line named #864 only, and it did not gate the repository going public either.
- **Why:** none recorded beyond the pick.
- **Supersedes:** none

### rr-src6-sentence-1 — the SRC-6 line names its exception

- **Date:** 2026-12-16
- **Decided by:** operator; the sentence was drafted by the arbiter and approved by name
- **Status:** in force
- **Question:** SRC-6's accepted-risk line says that the current tree is scrubbed, and the accepted home path (rr-home-path-accepted-1) is still in it. Should the sentence name that exception?
- **Decision:** Yes. The sentence reads: "The current tree is scrubbed, except for the home paths named below; history is not rewritten, for the same reason."
- **Why:** the arbiter's reason, put with the question: a reader would otherwise see the line and the residual under it contradict each other. The operator gave none of their own.
- **Supersedes:** rr-go-public-picks-2 (in part: the second sentence of SRC-6's accepted-risk line)

### rr-home-path-accepted-1 — the home path already on main is accepted

- **Date:** 2026-12-16
- **Decided by:** operator; the arbiter set the limits in the last two sentences of the Decision
- **Status:** in force
- **Question:** Owed t9/93 left two ends open for the development Mac's home directory path in committed files: accept it as it is, or revise the records that hold it. Which one, before the repository goes public?
- **Decision:** Accept it as it is, stated as a residual beside the SRC-6 accepted-risk line in `docs/release-engineering-followups.md`. The pick covers that one path only: other home and scratch paths are read by SRC-4's go-public disclosure scan. rr-home-path-owed-1's rule stands: a new commit carries no absolute home or scratch path.
- **Why:** the path shows a name that is already public, the folder the work sits in, this repository's name, and that development is mostly on a Mac.
- **Supersedes:** none
