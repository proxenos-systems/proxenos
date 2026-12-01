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

## The evidence this asked for now partly exists (gortyn/4.2, 2026-09-18)

gortyn/4.2's key-holding seat needed the same bound on a different path — a
per-(peer, reason) budget on `agent.request` / `grant.denied` refusals, where a
REMOTE member rather than a local component sets the rate — and its OPEN
QUESTION 5 required a measurement before the number.
`measure_the_refusal_rate_a_hostile_peer_can_force`
(`crates/proxenos-daemon/src/mesh_ssh_agent/tests/measure.rs`, opt-in behind
`PROXENOS_LIVE_AGENT_BUDGET_MEASUREMENT=1`) is that instrument, and it is
reusable here: it measures the rate a hostile source can force, the rate the
chain absorbs, and concrete reachable-reason witnesses (not an exhaustive census).

**Security-review correction, local macOS rerun.** With every refusal WARN
formatted and written to a temporary file, the measured verdict-denial path
produces 14,754 events/s; the chain appends populated denial pairs at 5,544
rows/s. Two rows per event imply 29,508 rows/s of unbudgeted demand, about
5.3 times that standalone capacity. The original 20,726/5,991 figures omitted
verdict-refusal logging and used sparse append payloads. Its seven-reason
sample also was not exhaustive; the corrected budget calculation uses all 41
registered reasons. Run and scope are recorded under OQ5 in the phase-4 PRD.
This supports measuring writer contention as well as disk growth; it does
not establish throughput on another platform, request path or logging sink.

**What this does and does not settle for the two numbers above.** It does not
measure the supervisor's own path: `mesh.snapshot_rejected` refusals arrive
from three sources on a 5 s poll tick, and a snapshot install costs far more
than an agent refusal, so the forceable rate there is certainly lower and is
still unmeasured. What it does establish is that the chain's capacity is the
right denominator, that the local populated-pair measurement is ~5,500
rows/s, and that the instrument to measure the numerator now exists and is cheap to point at another
path. Anyone moving `REJECTION_ROWS_PER_SOURCE_PER_TICK` should measure that
path the same way rather than reason from disk.

`MAX_DIRECTORY_ENTRIES_PER_LISTING` is untouched by this and stays open as
written.
