| Id | Date | Decision |
|---|---|---|
| rr-operator-3786 | 2026-12-31 | Operator: the size of the relay's process no longer blocks the release; the operator looks at it about once a month, as the runbook says. [§](#rr-operator-3786--the-relays-process-size-is-looked-at-once-a-month) |
| rr-operator-3746 | 2026-12-31 | Operator: a machine that comes back to a hosted relay counts a 64th of a first arrival toward the replacement of the coordinator's endpoint; the relay's program takes its memory from one pool. [§](#rr-operator-3746--what-a-returning-machine-counts-and-one-memory-pool) |

### rr-operator-3786 — the relay's process size is looked at once a month

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t9/182 carried the size of the relay's process at Gate RELEASE, to be decided again before the public launch. What stands in
  that gate's place?
- **Decision:** The operator's look at the size about once a month, by the command in `docs/beta/operator-runbook.md`, part B6. Nothing else waits
  for it. The operator also approved the words of that part and of the changelog entry on returning machines.
- **Why:** The operator accepted the recommendation.
- **Supersedes:** rr-operator-3285 (in part: the size blocks the release and is decided again before the public launch)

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
