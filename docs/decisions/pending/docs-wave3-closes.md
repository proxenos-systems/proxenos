| Id | Date | Decision |
|---|---|---|
| rr-fc-version-line-1 | 2026-12-22 | Operator: Firecracker moves from v1.16 to v1.19 before the first release with a Linux bundle (owed t9/166). [§](#rr-fc-version-line-1--firecracker-moves-to-v119-before-the-first-linux-bundle) |
| rr-posture-rows-7 | 2026-12-22 | Operator: three texts are completed: the outside-distribution list gets DIST-19 for the app half of owed `t13/208`, owed `t13/64` names a per-source limit on UDP 7842, and the security posture row of owed `t13/211` names its exception. [§](#rr-posture-rows-7--three-texts-completed-after-a-review) |
| rr-signing-split-1 | 2026-12-22 | Operator: the build and the signing become separate steps of the two release jobs that compile the desktop app before the first version tag; splitting them into separate jobs waits until after 1.0 (owed t9/161). [§](#rr-signing-split-1--the-signing-secrets-leave-the-build-steps-before-the-first-version-tag) |
| rr-t13-02-gate-1 | 2026-12-22 | Operator: owed t13/02, a seat that stays off the mesh after a network change, no longer blocks the release. It stays open and watched, a new sighting is fixed when it is seen, and a decision on it is due by the full public app store release; if it is still open at the release cut, it moves to `docs/future/`. [§](#rr-t13-02-gate-1--t1302-is-watched-and-does-not-block-the-release) |

### rr-fc-version-line-1 — Firecracker moves to v1.19 before the first Linux bundle

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Firecracker lists v1.16, the one line Proxenos ships and accepts, as out of support since 2026-12-03. No published fault was open against v1.16.2 that day. Does the line move before the first release with a Linux bundle, or does that release ship an unsupported line and say so?
- **Decision:** It moves to v1.19 before that release. Owed t9/166 carries the work and is a gate for it.
- **Why:** The operator accepted the recommendation and gave no further reason. The reason shown with it: the next fault found will not be fixed in v1.16.
- **Supersedes:** none

### rr-posture-rows-7 — three texts completed after a review

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** A review found three texts that say less, or more, than what was decided or built: the list for outside distribution does not name the app half of owed t13/208, which is due before an outside tester gets a build; owed t13/64's list for the new US relays leaves out the per-source limit that the relay's README asks for on UDP 7842; and the security posture row of owed t13/211 says without a condition that a session's capabilities are revoked before its close. Are they completed, in the words shown?
- **Decision:** Yes, all three as shown. The list gets DIST-19: the Mac app keeps proxd's log before an outside tester gets a build of it. Owed t13/64 names the limit. The row says that the capabilities are revoked first unless that revoke fails too, which is owed t13/193.
- **Why:** The operator accepted the recommendations and gave no further reason. The reasons shown with them: someone who works through the list would miss the item, a relay built from the other list could be flooded from one address on that port, and the row promised slightly more than the code does.
- **Supersedes:** rr-posture-rows-3 (in part: the words of the row for owed t13/211)

### rr-signing-split-1 — the signing secrets leave the build steps before the first version tag

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** partly superseded by rr-signing-split-2
- **Question:** Two release jobs compile the desktop app and hold signing secrets while they do: the Linux one the updater key, the macOS one the Apple credentials and the signing certificate (owed t9/161). Is that fixed in a small step before the first version tag with the full fix after 1.0, in full before that tag, or only after 1.0?
- **Decision:** The small step comes before the first version tag: the build and the signing become separate steps, and the secrets are there only for the signing. The full split, one job that builds with no secret and a second that only signs, comes after 1.0.
- **Why:** The operator accepted the recommendation and gave no further reason. The reasons shown with it: the small step takes the secrets away from the compilers and the dependencies, and the split is more work, mainly on macOS, where the inner programs are signed before the app that holds them. What the small step leaves was shown too: a hostile tool could still change what a later step of the same job runs.
- **Supersedes:** none

### rr-t13-02-gate-1 — t13/02 is watched and does not block the release

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/02: a seat that changes networks can stay off the mesh until proxd is restarted. It was seen twice, and its cause is suspected, not shown. Does it still block the release, and does proxd get a self-repair for the suspected cause now?
- **Decision:** It does not block the release. It stays open and watched. A new sighting is fixed when it is seen, and does not make it a blocker again. A decision on it is due by the full public app store release. If it is still open when the release is cut, it moves to `docs/future/` and stays watched there. There is no self-repair for now. The bound for a fix is at most 2 minutes off the mesh once the network is back.
- **Why:** The operator's reasons, in other words: a fix is hard to prove while the cause is not known for sure, the fault has not been seen for a while, and the operator and early testers can watch for it.
- **Supersedes:** rr-owed-gates-1117-1 (in part: Gate RELEASE for owed t13/02)
