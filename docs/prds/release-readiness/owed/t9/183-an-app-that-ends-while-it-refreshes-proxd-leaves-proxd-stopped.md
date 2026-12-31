# owed/release-readiness/t9/183 — An app that ends while it refreshes proxd leaves proxd stopped

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-12-31 — a read of the app's code, 2026-12-27

## The gap
The app refreshes its background service in two steps: it stops the running `proxd`, then starts the new one. On
macOS that is `launchctl bootout`, then `bootstrap` (`app/src-tauri/src/launchd.rs`, `install_login_item`). On Linux
it is `systemctl stop`, the copy of the files, then `restart` (`systemd.rs`, `deploy_unit_at_guarded`). The first
step waits until the old `proxd` has ended, on macOS up to about 50 s.

If the app ends in between, by Quit, by a closed window or by a crash, nothing does the second step. `proxd` then
stays stopped until the next login or until somebody starts it. The app holds a closing window only for an unsaved
relay draft, and on macOS it cannot hold Quit (`close_guard.rs`). By reading; nothing was run.

## Bounds
Only while a refresh runs. On macOS the refresh replaces no program file. On Linux it replaces up to three, one after
the other: the old file is moved aside, then the new one is renamed in, so none is half written. If the app ends in
that part, the set can be mixed, or one name can be without a file. Nothing puts the old files back. The next login
starts `proxd` on what is there, or cannot start it if its own file is the missing one. Turning launch-at-login on
takes the same two steps on macOS.

On Linux since #665 (`f4700be79`), which stops the service before its files are replaced. On macOS the two steps
are older, and the refresh uses them since #1090 (`337d33c7b`).

## Candidate fix
Let something that outlives the app do the second step, or let the app look at its next start whether a refresh
was cut short and finish it. On Linux it copies all the files again before the start. A test ends the app's side
between the two steps and expects `proxd` to run again.
