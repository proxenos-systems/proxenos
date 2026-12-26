# owed/release-readiness/t9/177 — The AppImage's daemon refresh has not run from a real AppImage

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-5, the first tagged release): if the refresh or the login service fails
> in the AppImage, every Linux user keeps the old daemon after each update of the app.
> **Filed:** 2026-12-25 — #1090, from its second review

## The gap

By the code, the app started from the AppImage took its own `proxd` for an installed one until #1090. The login
service then named a path in the AppImage's mount, which ends with the app, and every refresh was refused. #1090
changes both. Its tests run on Linux in CI, on folders made for them and with systemd's answers written into the
tests. Nobody has seen the fixed app turn on the login service, take an update and refresh the daemon from an
AppImage. `t9/26` is about the updater, on a Mac.

## Bounds

- No release exists, so no user is affected today.
- The shape of systemd's answer about the service's program was read on one machine, systemd 262. An answer of
  another shape gives no offer.
- An app started from an AppImage that a person unpacked is not covered by the run below.

## Candidate fix

One run on a Linux desktop, in an account of its own, with two builds and a throwaway updater key:
- Start the old AppImage and turn on the login switch. Update in Settings to the new one, connect, press Refresh daemon.
- Read, after each step, which `proxd` runs, its version, and the program that the service names.
- After the refresh: one `proxd`, the new version, started from the copy in the state folder. The same after the app
  is closed, and after a new login.
- Close this item with the readings.
