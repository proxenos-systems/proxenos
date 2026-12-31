| Id | Date | Decision |
|---|---|---|
| rr-operator-3749-2 | 2026-12-31 | Operator: the desktop app's clippy, tests and docs run in the existing, required Windows lane of CI, and `scripts/gate.sh win` runs the app's clippy too. [§](#rr-operator-3749-2--the-required-windows-lane-checks-the-desktop-app-too) |

### rr-operator-3749-2 — the required Windows lane checks the desktop app too

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The desktop half of the app was never compiled for Windows in CI. May its three checks (clippy, tests, docs) run in the existing Windows lane, which a merge needs, or in a job of its own that is not required? May `scripts/gate.sh win` get the app's clippy line?
- **Decision:** Yes to both: the existing required lane, and the line in the gate. No other change of CI.
- **Why:** The operator gave no reason. Shown with the question: in the required lane every pull request shows at once whether the app still builds for Windows, and a red there stops a merge; a job that is not required can stay red unseen.
- **Supersedes:** none
