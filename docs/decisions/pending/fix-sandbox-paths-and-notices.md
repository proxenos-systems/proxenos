| Id | Date | Decision |
|---|---|---|
| rr-sandbox-path-refusal-1 | 2026-12-21 | Operator: a Linux sandbox whose control-socket path is too long is refused up front with the fix, `unavailable` on both tiers, and the micro-VM tier is absent at startup on such a host. [§](#rr-sandbox-path-refusal-1--a-state-directory-too-long-for-a-sandboxs-sockets) |
| rr-doctor-state-dir-lines-1 | 2026-12-21 | Spent. Operator: approved the three forms of the state-directory line that `proxenos-doctor virtualization` prints. |

### rr-sandbox-path-refusal-1 — a state directory too long for a sandbox's sockets

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** Linux binds a Unix socket at a path of at most 107 bytes, and each sandbox's sockets are bound under proxd's state directory. With a longer one, a container create failed as a raw `internal` error, and a micro-VM create as an `internal` one that named the limit (owed/release-readiness/t7/07). What should a user see, and when?
- **Decision:**
  1. The create is refused before anything is allocated, with one text on both tiers: the path, its length, the limit, and a shorter `--state-dir` as the fix.
  2. The refusal is `unavailable`, no longer `internal`.
  3. The micro-VM tier is absent at startup on such a host, with that reason.
- **Why:** The operator took the recommendation and gave no reasons of their own. On record: a host that cannot run a tier is refused with the reason and the fix, never with a raw error.
- **Supersedes:** none
