# owed/release-readiness/t13/231 — Settings does not say that the login daemon was refused because another daemon runs

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** fix-optimization
> **Blocking:** Not blocking; with the next PR that changes the app's Settings.
> **Filed:** 2026-12-31 — the reading of `docs/future/0020`'s fix before its first push; number assigned by the orchestrator

## The gap

"Launch at login" in Settings starts the daemon of the default state folder without a look at who listens. Where
another daemon of the same user runs from another state folder, the new one now refuses to start (`docs/future/0020`),
and launchd or systemd starts it again and again. The switch is on, and nothing beside it says why no daemon came up:

- On macOS it reads "On · running now", which is wrong here: `running` only means that launchd has the job loaded
  (`is_loaded` in the app's `launchd.rs`).
- On Linux it reads "On · not running now", without a reason (`is_active` in `systemd.rs`).

The reason stands in `proxd.last-error.log` on a Mac and in the journal on Linux. The app names the other daemon only
when it tries to connect.

## Bounds

- By reading, not run.
- Before 0020's fix the second daemon took the socket and ran, so the switch was right and the first daemon was cut off.
- Any other start that is refused again and again reads the same on macOS.
- Setup's button looks first (`daemon_socket_taken`); only the switch does not.

## Candidate fix

The switch looks before it starts the daemon, as Setup's button does, and a line beside it names the other daemon. On
macOS "running now" is asked of the process, not of the loaded job. The words on the screen are the operator's to
approve.
