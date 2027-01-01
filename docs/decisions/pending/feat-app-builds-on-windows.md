| Id | Date | Decision |
|---|---|---|
| rr-operator-3819-1 | 2026-12-31 | Operator: on Windows the app reads and changes the settings and the endpoint key of a state directory only while a daemon holds that directory's lock; otherwise it refuses and says so. [§](#rr-operator-3819-1--on-windows-the-app-uses-only-a-state-directory-that-a-daemon-holds) |
| rr-operator-3817-1 | 2026-12-31 | Operator: the nightly refresh of the Windows runner builds the desktop app too, and `scripts/gate.sh win` builds the app's docs; both in #1226, which merges only once the app no longer uses the wrong state directory on Windows. [§](#rr-operator-3817-1--the-nightly-refresh-and-the-gate-cover-the-windows-app) |
| rr-operator-3749-2 | 2026-12-31 | Operator: the desktop app's clippy, tests and docs run in the existing, required Windows lane of CI, and `scripts/gate.sh win` runs the app's clippy too. [§](#rr-operator-3749-2--the-required-windows-lane-checks-the-desktop-app-too) |
| rr-operator-3727-1 | 2026-12-31 | Operator: the limit of the iOS simulator step in CI goes from 25 to 30 minutes; the job's limit of 45 stays, and no retry or skip comes with it. [§](#rr-operator-3727-1--the-ios-simulator-step-may-take-30-minutes) |

### rr-operator-3819-1 — on Windows the app uses only a state directory that a daemon holds

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** On Windows every daemon answers on one pipe, which does not say which state directory it uses. May the app look whether a daemon holds the lock of the directory in Settings before it uses the settings and the key there, and refuse otherwise?
- **Decision:** Yes, for Windows only, with two approved texts: one for a directory that the connected daemon does not use, one for a look that fails. The app pings the daemon before each look. No wire field.
- **Why:** The operator gave no reason. Shown with the question: "Make a new key" in the wrong directory leaves the daemon's old key valid. Left out: the daemon naming its directory (a permanent wire field), allowing only the default directory, and refusing at connect.
- **Supersedes:** none

### rr-operator-3817-1 — the nightly refresh and the gate cover the Windows app

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The review of #1226 found that `refresh-windows` does not build the app, that `scripts/gate.sh win` does not build its docs, and that on Windows the app can use the settings and the key of a state directory that is not the connected daemon's. Does #1226 merge with these named as limits?
- **Decision:** No. The first two are fixed in #1226 now. The third is fixed there too, and #1226 is not merged before it.
- **Why:** The app for Windows is not shipped yet, so merging early gains little.
- **Supersedes:** none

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
