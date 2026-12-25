| Id | Date | Decision |
|---|---|---|
| rr-operator-root-keychain-4 | 2026-12-25 | Operator: approved by name what the second keychain change of the root app takes out or adds beyond the lines approved on 2026-12-24: the second try of the move at an import, one comment in the guard script, and a dated note at DIST-15. The merge and any install come back to the operator. [§](#rr-operator-root-keychain-4--the-last-lines-of-the-second-keychain-change) |

### rr-operator-root-keychain-4 — the last lines of the second keychain change

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The lines of the second change, which takes the moving code out, are approved (rr-operator-root-keychain-3). Three texts came up later. Shall the ten lines go that try the move again at an import in `ContentView.swift`, shall one comment above the new entry in `ios/tools/assert-bounded-egress.sh` say that the moving code is out again, and shall a dated note at DIST-15 in the release plan say that the item is Fixed?
- **Decision:** Yes to all three, as shown. The merge and any install come back to the operator.
- **Why:** The reasons shown: the app does not compile with the ten lines once the moving code is out, and the file is then as it was before #1079. Shown as the cost: when the keychain cannot be read at launch, the app shows no root until it is started again or Create is pressed, which loads the existing key.
- **Supersedes:** none
