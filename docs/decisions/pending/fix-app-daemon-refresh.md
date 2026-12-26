| Id | Date | Decision |
|---|---|---|
| rr-operator-app-refresh-1 | 2026-12-25 | Operator: an app update never restarts the running daemon, the app offers to; and only a `proxd` in the temporary folder of an AppImage's run is never an external one. [§](#rr-operator-app-refresh-1--an-app-update-offers-the-refresh) |

### rr-operator-app-refresh-1 — an app update offers the refresh

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The rules said that the daemon updates with the app on macOS. By the code, an update replaces `proxd`'s file and leaves the old daemon running, and a Mac offered no refresh. What should the rules say, for both platforms? And when is a `proxd` in an AppImage's folder the app's own?
- **Decision:** An update never restarts the running daemon. The app offers a refresh on both platforms, only for a strictly newer bundle, and only for a daemon that is its own to refresh. A `proxd` in the temporary folder of an AppImage's run is never an external one. One in a folder that a person unpacked is external, unless the app itself runs from there.
- **Why:** A restart ends running sandboxes, so it is the person's to start. A folder that a person unpacked stays, and its daemon is theirs.
- **Supersedes:** none
