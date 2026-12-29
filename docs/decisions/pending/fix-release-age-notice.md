| Id | Date | Decision |
|---|---|---|
| rr-operator-3286 | 2026-12-28 | Operator: a release build of the desktop app carries its own date and says when that is more than 90 days ago; a release at least every 60 days. A second key that signs "still current" is not built now (`future/0336`). [§](#rr-operator-3286--the-app-says-when-its-release-is-old) |
| rr-operator-3401 | 2026-12-28 | Operator: the line in Settings about an old release gives the address of a guide to updating by hand, `docs/user/updating.md` on `main`. That file never moves. [§](#rr-operator-3401--the-line-about-an-old-release-leads-to-a-guide) |

### rr-operator-3286 — the app says when its release is old

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Whoever serves the update file can keep serving an old one, and the app then finds nothing newer (owed t13/61). How does the app notice: by its own release's date, or by a second key that signs every week that a release is still current?
- **Decision:** By the date. A release build carries the commit date of its tag. When that is more than 90 days ago, Settings says so and has a dot; nothing is blocked. A release is published at least every 60 days, even a small one. It belongs in the first release of the app. The second key becomes an item without a date, `future/0336`.
- **Why:** The operator took the recommended way. The reasons given with the question: the date needs no new key, no network call and no scheduled job, and whoever serves the update file cannot suppress it. A second key would notice sooner, but is worth its cost only if it is kept outside GitHub.
- **Supersedes:** rr-w1-9 (in part: point 4's description of the protection; its gate stays); rr-posture-rows-17 (in part: the row for owed t13/61)

### rr-operator-3401 — the line about an old release leads to a guide

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** When the release is more than 90 days old and the check finds nothing, where does the line in Settings send the user: to the releases page, or to instructions for updating by hand?
- **Decision:** To instructions. The line's last sentence gives the address of a new guide, `docs/user/updating.md` on `main`, and the guide links the releases page. The file is never moved, renamed or deleted, and a test holds that Settings names it and that it is there.
- **Why:** The releases page lists files, but does not say how to replace the app or what to do about the running daemon. A released app shows the address for good, so it had to be settled before the first release.
- **Supersedes:** none
