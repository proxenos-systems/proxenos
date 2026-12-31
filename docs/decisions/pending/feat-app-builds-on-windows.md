| Id | Date | Decision |
|---|---|---|
| rr-operator-3749-2 | 2026-12-31 | Operator: the desktop app's clippy, tests and docs run in the existing, required Windows lane of CI, and `scripts/gate.sh win` runs the app's clippy too. [§](#rr-operator-3749-2--the-required-windows-lane-checks-the-desktop-app-too) |
| rr-operator-3727-1 | 2026-12-31 | Operator: the limit of the iOS simulator step in CI goes from 25 to 30 minutes; the job's limit of 45 stays, and no retry or skip comes with it. [§](#rr-operator-3727-1--the-ios-simulator-step-may-take-30-minutes) |

### rr-operator-3749-2 — the required Windows lane checks the desktop app too

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The desktop half of the app was never compiled for Windows in CI. May its three checks (clippy, tests, docs) run in the existing Windows lane, which a merge needs, or in a job of its own that is not required? May `scripts/gate.sh win` get the app's clippy line?
- **Decision:** Yes to both: the existing required lane, and the line in the gate. No other change of CI.
- **Why:** The operator gave no reason. Shown with the question: in the required lane every pull request shows at once whether the app still builds for Windows, and a red there stops a merge; a job that is not required can stay red unseen.
- **Supersedes:** none

### rr-operator-3727-1 — the iOS simulator step may take 30 minutes

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The iOS simulator step in CI had a limit of 25 minutes. May it be 30?
- **Decision:** Yes, for this step only. The job's limit stays at 45. The yes covers no other limit, no retry and no skip.
- **Why:** The operator gave no reason. A run on #1217 had taken 21 minutes 6 seconds; why is not known.
- **Supersedes:** none
