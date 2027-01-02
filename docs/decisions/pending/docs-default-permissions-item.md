| Id | Date | Decision |
|---|---|---|
| rr-operator-3892 | 2027-01-01 | Operator: that nobody has tried the way to an SSH permission for a tester becomes an item, t13/235, which holds the first outside tester; until it is settled, the testers' page says that SSH between machines is not ready for testers yet. [§](#rr-operator-3892--testers-get-no-ssh-between-machines-before-the-way-is-tried) |
| rr-operator-3690 | 2026-12-31 | Operator: default permissions made on the phone become an item of their own, t13/232, which does not hold the first public release; before that release the README and the release text say what each kind of SSH needs. The security page's row on t13/83 and two paragraphs for beta testers say what is true now. [§](#rr-operator-3690--default-permissions-from-the-phone-are-their-own-item) |

### rr-operator-3892 — testers get no SSH between machines before the way is tried

- **Date:** 2027-01-01
- **Decided by:** operator
- **Status:** in force
- **Question:** The testers' page told testers to ask the operator for an SSH permission. The review of #1214 found that the page's table does not name the member list that the operator then needs, and that the runbook has no step for it. Nobody has tried that way. What does the page say, and what does this hold?
- **Decision:** The untried way becomes an item, t13/235, which holds the first outside tester. Until it is settled, the page says that SSH between machines is not ready for testers yet.
- **Why:** nobody had tried it.
- **Supersedes:** rr-operator-3690 (in part: the paragraph on SSH)

### rr-operator-3690 — default permissions from the phone are their own item

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3892
- **Question:** Owed t13/83 asked for three things on the phone: adding a machine by its public identity, a first mesh, and default permissions. The first two are on `main`, the third is not built. Without permissions the machines of a mesh find each other and use each other's models, but SSH over the mesh does not work at the default setting, and SSH signing with a key that another machine holds works at none. Does the third part hold the first public release? What does the security page's row on t13/83 say now, and what do beta testers read on SSH and on using another machine's models?
- **Decision:** The third part becomes an item of its own, t13/232, and does not hold the release. Before the first public release, the README and the release text say what each kind of SSH needs. The security page's row and two paragraphs in `docs/beta/README.md`, one on SSH and one on the settings for using another machine's models, are approved word for word, after a check against the code corrected the first wording; rr-operator-3892 replaces the one on SSH.
- **Why:** Shown with the question: with this choice a new user reads about SSH signing with another machine's key and cannot use it yet; holding the release would have needed a design and a build of unknown size first.
- **Supersedes:** none
