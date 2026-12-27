| Id | Date | Decision |
|---|---|---|
| rr-operator-dist-15-1 | 2026-12-25 | Operator: before an outside tester gets a build, DIST-15 of the release plan now asks that the root app's stored keychain items have moved to the new name and that the moving code is out again. [§](#rr-operator-dist-15-1--dist-15-asks-for-the-whole-keychain-change) |
| rr-operator-root-keychain-3 | 2026-12-24 | Operator: approved by name the exact lines of the two changes to the root app's guarded files and its guard script: the first moves the keychain items, the second takes the moving code out. The merge and the installs come back to the operator. [§](#rr-operator-root-keychain-3--the-exact-lines-of-the-two-changes) |
| rr-operator-root-keychain-2 | 2026-12-24 | Operator: LLM Root's stored keychain items move once, inside the app, to the name `systems.proxenos.Root`; the moving code comes out again before outside testers get a build. [§](#rr-operator-root-keychain-2--the-root-apps-keychain-name-and-how-it-changes) |

### rr-operator-dist-15-1 — DIST-15 asks for the whole keychain change

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** DIST-15 in the release plan's "Before outside distribution" list asks only that the root app's keychain service string is renamed, and says that the method is still open. The method is chosen (rr-operator-root-keychain-2). Shall the line ask instead that the stored keychain items have moved to the new name and that the moving code is out again?
- **Decision:** Yes, in the words shown.
- **Why:** The reasons shown: the line asked for the rename only, and the moving code has to be out again too before an outside tester gets a build.
- **Supersedes:** none

### rr-operator-root-keychain-3 — the exact lines of the two changes

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** Edits to the root app's guarded files come to the operator by name, with their lines (rr-compose-q3-1). Are these the lines of the first change, which moves the items, and of the second, which takes the moving code out, in `SecureEnclaveSigner.swift`, `Baseline.swift` and `ios/tools/assert-bounded-egress.sh`? And does any device besides the two already known hold a root made by either build?
- **Decision:** Both sets of lines are approved as shown. No further device holds a root. The approval covers the lines and their commits. The merge and the installs on the devices come back to the operator.
- **Why:** The reasons shown: a trial on the simulator with dummy items passed and changed no line; nothing is overwritten, and a move cut short starts again. Shown as the cost: the guard script no longer notices the production bundle id written elsewhere in the app's Swift files.
- **Supersedes:** none

### rr-operator-root-keychain-2 — the root app's keychain name and how it changes

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** The root app's keychain service string is renamed before outside testers get builds (rr-root-keychain-name-1). Three ways were shown: a one-time move of the stored items inside the app, new roots for both meshes, or an app that reads both names. Shall the move be planned, to the name `systems.proxenos.Root`?
- **Decision:** Yes: the one-time move, to that name. The moving code comes out again before outside testers get a build.
- **Why:** The reasons shown: both roots stay and no machine is paired again. New roots would mean pairing both meshes again and signing every grant again, and an app that reads both names would never lose the old one. The name is the operator's own proposal: it is spelt like the bundle id, so one name is left instead of two.
- **Supersedes:** none
