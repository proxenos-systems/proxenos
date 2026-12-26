# owed/release-readiness/t9/177 — The AppImage's daemon refresh has not run from a real AppImage

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-5, the first tagged release): if the refresh or the login service fails
> in the AppImage, every Linux user keeps the old daemon after each update of the app.
> **Filed:** 2026-12-25 — #1090, from its second review
> **Fixed:** PR #1090 (2026-12-26) — shipped app/src-tauri/src/proxd_refresh.rs::in_an_appimage; deviation one run on one Linux desktop, and the first start at the new login failed and the service's restart brought it up (t9/178); pin none the item asks for a run of two built AppImages with a person at a desktop, which no test here does; run none; applies when the app runs from an AppImage and its login switch is on

## The gap

By the code, the app started from the AppImage took its own `proxd` for an installed one until #1090. The login
service then named a path in the AppImage's mount, which ends with the app, and every refresh was refused. #1090
changes both. Its tests run on Linux in CI, on folders made for them and with systemd's answers written into the
tests. Nobody has seen the fixed app turn on the login service, take an update and refresh the daemon from an
AppImage. `t9/26` is about the updater, on a Mac.

**Update, 2026-12-26: run once, as below.** The readings are under "Candidate fix".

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

**The run, 2026-12-26,** on one Linux desktop with systemd 262, from `main` at 1ed7e06f (0.31.1) to #1090 at e8a7178d, numbered 0.31.90 for the test:
- Switch on: one `proxd`, 0.31.1, and the service names the AppImage's mount. After the update: the same process, still 0.31.1, its mount still there. Settings showed the dot and the offer.
- After Refresh daemon, about 2 seconds: one new `proxd`, 0.31.90, from the copy in the state folder, which the service now names. With the app closed: the same process. After a new login: one `proxd`, 0.31.90, from that copy, at the service's second start (`t9/178`).
- Not shown: another desktop or distribution, a refresh with sandboxes running, an update from the real address.
