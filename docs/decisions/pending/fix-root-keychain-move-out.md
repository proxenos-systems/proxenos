| Id | Date | Decision |
|---|---|---|
| rr-operator-root-keychain-5 | 2026-12-25 | Operator: two of the ten lines whose removal rr-operator-root-keychain-4 approved stay, the comment and the line with which an import finds a root that the launch did not; and the closed item says what a backup made before the move does. [§](#rr-operator-root-keychain-5--two-of-the-ten-lines-stay-and-the-limit-of-old-backups) |
| rr-operator-root-keychain-4 | 2026-12-25 | Partly superseded by rr-operator-root-keychain-5. Operator: approved by name what the second keychain change of the root app takes out or adds beyond the lines approved on 2026-12-24: the second try of the move at an import, one comment in the guard script, and a dated note at DIST-15. The merge and any install come back to the operator. [§](#rr-operator-root-keychain-4--the-last-lines-of-the-second-keychain-change) |

### rr-operator-root-keychain-5 — two of the ten lines stay, and the limit of old backups

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The first review of the change found two things. (1) Ten lines were to go from `importRequest` in `ContentView.swift`, because the app does not compile with them once the moving code is out. That is true of eight. Shall the other two stay, the comment and the line that sets `rootExists` when an import finds a root? (2) A device restored from a backup made before the move shows no root and no restore warning. Shall this stay without code, with a sentence about it in the closed owed item?
- **Decision:** Yes to both. The merge and any install come back to the operator.
- **Why:** The reasons shown: without the two lines, a keychain read that fails at launch keeps Sign off until the app is started again or Create is pressed, while on main an import puts it right; and in the drill of 2026-09-30 a root restored through Finder could not sign either, so such a device is paired again in any case.
- **Supersedes:** rr-operator-root-keychain-4 (in part: the removal of the comment and the line that set `rootExists` at an import)

### rr-operator-root-keychain-4 — the last lines of the second keychain change

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-root-keychain-5
- **Question:** The lines of the second change, which takes the moving code out, are approved (rr-operator-root-keychain-3). Three texts came up later. Shall the ten lines go that try the move again at an import in `ContentView.swift`, shall one comment above the new entry in `ios/tools/assert-bounded-egress.sh` say that the moving code is out again, and shall a dated note at DIST-15 in the release plan say that the item is Fixed?
- **Decision:** Yes to all three, as shown. The merge and any install come back to the operator.
- **Why:** The reasons shown: the app does not compile with the ten lines once the moving code is out, and the file is then as it was before #1079. Shown as the cost: when the keychain cannot be read at launch, the app shows no root until it is started again or Create is pressed, which loads the existing key.
- **Supersedes:** none
