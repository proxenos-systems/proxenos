| Id | Date | Decision |
|---|---|---|
| rr-test-rigs-measure-3 | 2026-12-21 | Arbiter: the daemon tests on a Mac share one guest-image unpack, copied into each state dir, which removes a measured cost; the cause of the 30 s start timeouts stays open. [§](#rr-test-rigs-measure-3--one-shared-macos-guest-unpack-for-the-daemon-tests) |

### rr-test-rigs-measure-3 — one shared macOS guest unpack for the daemon tests

- **Date:** 2026-12-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** owed/release-readiness/t9/144's measurement did not reproduce the "discovery file did not appear in 30s" failures, but it found that nearly all of a daemon's start on a Mac is its own unpack of the macOS guest image. Should the test rig share one unpack, should the measurement be repeated on a nearly full disk image, or should the item close with its cause open?
- **Decision:** Share one unpack. Each state dir gets its own copy of the three files, not a link, so a run with another image cannot take them from a running daemon. The shared copy counts as whole only when its hash and all three file sizes match, one test keeps running the daemon's own unpack, and a timed-out wait reports what it found. t9/144 stays Owed.
- **Why:** The unpack is the measured cost, and removing it lengthens no wait and adds no retry or skip. It does not name the cause, so nothing may say the failures are fixed.
- **Supersedes:** none
