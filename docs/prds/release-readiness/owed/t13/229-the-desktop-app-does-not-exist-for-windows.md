# owed/release-readiness/t13/229 — The desktop app does not exist for Windows
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Filed:** 2026-12-31 — operator, with the plan for `t13/90`

## The gap

The desktop app is built for macOS and Linux. On Windows a person has the daemon,
the helper service and the command line only. There is no window that shows the
machines, grants and sandboxes, and no documented way to enroll a provider's key
(`t13/158`).

## Bounds

- The daemon itself runs on Windows. In the app, the part that installs, starts and
  refreshes the daemon exists for macOS and Linux only (`daemon_lifecycle`,
  `app/src-tauri/src/lib.rs`). On Windows `no_service.rs` refuses each such call,
  and the Settings and Setup pages keep the macOS words for it.
- The Windows pipe does not name its daemon's state directory. The app uses the one in
  Settings only while its lock is held; a `proxd join` or `leave` there holds it too.
- The app for people starts once the installer that `t13/90` owes has passed its
  live test (operator, 2026-12-30). One part came first (operator, 2026-12-31) and is
  done: the app's Rust half compiles for Windows, its tests run there, and CI does both.
- Older texts leave a Windows app out, among them the plan of `byzantion/phase-6`
  ("standing non-goal") and `docs/architecture/linux-packaging.md` ("out of
  scope"). They stay as they are.

## Candidate fix

The same app, built for Windows and installed by the installer of `t13/90`.
Windows 11 only.
