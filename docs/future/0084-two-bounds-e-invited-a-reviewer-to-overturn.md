# future/0084 — two mesh-supervisor bounds Group E chose and explicitly invited a reviewer to overturn

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Nothing. Both are live, tested, and defensible; they are recorded
> here because they were picked without a measurement and their author said so.
> **First flagged:** repo-correctness hardening M8 (2026-08-19), Group E's close.
> **Owner:** founder

## The two numbers

**`REJECTION_ROWS_PER_SOURCE_PER_TICK: u32 = 4`**
(`crates/proxenos-mesh/src/supervisor.rs:1111`, and re-exported, so
`proxenos-agora`'s coordinator tests assert against it.)

R27's budget: how many distinct `mesh.snapshot_rejected` rows one source may
append to the hash chain per supervisor tick, on top of the fingerprint memo that
already collapses repeats. Tick-driven rather than wall-clock so the bound is
deterministic and testable without a sleeping test — that part is a design
decision, not a guess. The number 4 is the guess.

**`MAX_DIRECTORY_ENTRIES_PER_LISTING: usize = 512`**
(`crates/proxenos-mesh/src/supervisor.rs:1096`.)

The cap on entries taken from one coordinator directory listing.

## What would make either wrong

For the rejection budget: a fleet where several *distinct* malformed snapshots
legitimately arrive per tick would have real refusals suppressed, and the
`suppressed` counter — which exists precisely so the chain never under-reports —
would carry them instead of the rows. That is a forensic loss, not a security
one, but it is the direction to watch. Too high, and the disk-fill this bound
exists to prevent comes back proportionally.

For the directory cap: 512 is comfortably above any fleet size contemplated
today, so the failure mode is silent truncation of a legitimately larger
directory rather than pressure. Worth confirming that truncation is observable
when it happens rather than merely bounded.

## Why they are recorded as design-input rather than fixed

Both bounds are the right *shape*: bounded beats unbounded, and every alternative
considered (unbounded, wall-clock, per-peer) is worse for reasons that are written
at their definitions. Neither number has a measurement behind it, and inventing
one after the fact would be worse than saying so. This entry exists so the next
person to touch the mesh supervisor at scale knows these two are open to being
moved, and knows what evidence would move them.
