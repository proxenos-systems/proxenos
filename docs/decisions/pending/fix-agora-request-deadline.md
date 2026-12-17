| Id | Date | Decision |
|---|---|---|
| rr-t13-165-limit-1 | 2026-12-17 | Arbiter (provisional, pending the PR's review rounds): the coordinator limits one directory entry to 1,024 bytes and 16 service names, and stores an exact-size copy. A larger one is refused with the existing refusal, and the earlier entry stays. [§](#rr-t13-165-limit-1--one-directory-entry-has-a-size-limit) |
| rr-t13-165-r1-1 | 2026-12-16 | Arbiter (provisional, pending the PR's review rounds): the limit on one wait stays 30 seconds and covers the whole frame. The code comment and t13/165's close say what link speed the largest frame needs. How a client on a slower link redials is owed t13/167. [§](#rr-t13-165-r1-1--the-limit-stays-30-seconds-for-the-whole-frame) |
| rr-t13-165-plan-1 | 2026-12-16 | Arbiter (provisional, pending the PR's review rounds): the membership question is asked again before a request is dispatched, not after it, and under agora's policy only; a wait that runs out closes a single-mesh connection with the existing code 4 and the reason `request-deadline`; the notice after an install gets the same limit in both loops. [§](#rr-t13-165-plan-1--where-the-question-is-asked-again-and-what-a-limit-does) |
| rr-t13-165-lane-1 | 2026-12-16 | Arbiter (provisional, pending the PR's review rounds): owed t13/165 is fixed in a PR of its own. The single-mesh loop's read and write each get a time limit, as the hosted loop's have, and the membership question is asked again before a request is answered. Agora's admission itself does not change. [§](#rr-t13-165-lane-1--the-fix-is-a-pr-of-its-own) |

### rr-t13-165-limit-1 — one directory entry has a size limit

- **Date:** 2026-12-17
- **Decided by:** arbiter
- **Status:** in force
- **Question:** How large may one member's directory entry be, and what happens to a larger one?
- **Decision:** At most 1,024 bytes encoded, and at most 16 service names. A larger entry is refused with the existing refusal, in fixed words and the limit's number, and the member's earlier entry stays. The coordinator stores an exact-size copy of an accepted entry.
- **Why:** A seat's entry takes about 110 bytes today, and under 350 with every service a seat publishes and the longest host name in a relay address with no path, so the limit leaves room for more services. A relay address with a very long path can still take an honest entry over the limit. The count is there because a short name takes more memory than bytes.
- **Supersedes:** none

### rr-t13-165-r1-1 — the limit stays 30 seconds for the whole frame

- **Date:** 2026-12-16
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The limit covers a whole frame, not progress on it, so a peer whose link is too slow for its frame loses the session, redials and starts again. Does the limit change?
- **Decision:** No. It stays 30 seconds for the whole frame. The code comment and t13/165's close say what link speed the largest frame needs. A client delay that grows, and a cause that shows at the default log level, are owed t13/167.
- **Why:** A snapshot of 1,000 members needs a link of about 85 kbit/s, computed at about 320 bytes a member. A growing delay is a new mechanism and does not belong inside this fix.
- **Supersedes:** none

### rr-t13-165-plan-1 — where the question is asked again, and what a limit does

- **Date:** 2026-12-16
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The single-mesh coordinator loop gets a time limit on each request. Where is the membership question asked again, what does a limit that runs out do to the connection, and does the notice after an install get a limit too?
- **Decision:**
  1. Before dispatch only, under agora's policy only, and it is the question the loop already asks at entry and after an install. A seat's own check and its order do not change.
  2. A wait that runs out closes the connection with the existing protocol-error code and the reason `request-deadline`.
  3. The notice gets the same limit in the single-mesh loop and in the hosted one. The hosted loop ends its session there, as it does when a bound session's read or write runs out. Nothing else in the hosted loop changes.
- **Why:** Asked after dispatch as well, the question would give a member whose own publish removes it a close instead of its answer. On a seat the supervisor's registry also holds the connection, so a loop that only ended would leave it open. The notice waits on the peer as a read or a write does.
- **Supersedes:** none

### rr-t13-165-lane-1 — the fix is a PR of its own

- **Date:** 2026-12-16
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The review of #864 found that agora's single-mesh coordinator loop puts no time limit on one request. Is that fixed in #864 or apart from it, and what does the fix cover?
- **Decision:** In a PR of its own, after #864. The loop's read and write each get a time limit, as the hosted loop's have, and the membership question is asked again before a request is answered. Each way out of a wait has a test shown to fail without its line. Agora's admission itself does not change.
- **Why:** #864 changes the same loop and keeps agora's admission as it was, so a change to how agora serves belongs in its own review.
- **Supersedes:** none
