| Id | Date | Decision |
|---|---|---|
| rr-operator-3746 | 2026-12-31 | Operator: a machine that comes back to a hosted relay counts a 64th of a first arrival toward the replacement of the coordinator's endpoint; the relay's program takes its memory from one pool. [§](#rr-operator-3746--what-a-returning-machine-counts-and-one-memory-pool) |

### rr-operator-3746 — what a returning machine counts, and one memory pool

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** What does a machine count that comes again to a hosted relay since the last replacement of its coordinator's endpoint? And how many
  pools does the relay's program take its memory from?
- **Decision:** Under a key that is proven, a machine's first arrival counts one and each further one a 64th; one that is refused or fails counts one
  each time. The operator also approved the sentence in `docs/architecture/invariants.md` that says so. The service template sets
  `MALLOC_ARENA_MAX=1`.
- **Why:** The operator accepted the recommendation.
- **Supersedes:** rr-operator-3309 (in part: how much an arrival counts); rr-operator-3057 (in part: how much an arrival counts)
