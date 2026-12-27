| Id | Date | Decision |
|---|---|---|
| rr-operator-3058 | 2026-12-27 | Operator: the free relay's speed limit is documented instead of raised until ssh no longer stalls; the limit is at least 125 kB/s per connection, and the words for users are approved. [§](#rr-operator-3058--the-free-relays-speed-limit-is-documented) |

### rr-operator-3058 — the free relay's speed limit is documented

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** A device that sends bulk through a speed-limited relay makes ssh to or from it stall, and new connections can fail (owed/release-readiness/t13/20). Is the free relay's limit set high enough to ease that, 500 kB/s or more, or is the stall documented, with a lowest limit?
- **Decision:** It is documented. The limit is never below 125 kB/s per connection, which rules out 50 kB/s. The words for users are approved, letter for letter: the "Speed" line of `future/0190` §10. T8.2 measures two more cases, ssh with one and with three bulk transfers running, on the iroh version we ship; if 125 kB/s cuts running sessions there, the lowest limit goes up. The final speed and burst stay with T8.2 and the operator.
- **Why:** By arithmetic, four times the rate costs four times as much at steady full use and still leaves 2 to 5 seconds of delay, because the queue stays as long. Shortening the queue may be possible in our own code; it is untested and later work.
- **Supersedes:** none
