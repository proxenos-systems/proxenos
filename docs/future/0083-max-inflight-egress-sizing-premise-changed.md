# future/0083 — `MAX_INFLIGHT_EGRESS`'s stated sizing basis stopped being true in the same batch

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Nothing. 256 is a safe number — it is now conservative rather
> than wrong. What has expired is the *reason* recorded beside it.
> **First flagged:** repo-correctness hardening (2026-08-19) — Groups A and D
> landed the two halves on the same day, and the collision surfaced in the
> integration pass.
> **Owner:** founder

## The two halves

**Group D (M7b)** capped concurrently-served egress connections daemon-wide and
wrote the number's justification beside it
(`crates/proxenos-sandbox/src/egress/mod.rs:93`):

> 256 tunnels cost ~512 descriptors (client + upstream), which leaves headroom
> under a **1024 soft `RLIMIT_NOFILE`** for the SQLite pool, the listeners, and
> the per-sandbox control channels.

**Group A (R3)** made the 9p share plane's fid ceiling mean something by giving
the daemon the descriptor budget that ceiling assumes: `raise_nofile_soft_limit()`
runs at startup before the Firecracker tier is offered, asking for
`NOFILE_TARGET` = **262144**, bounded by the hard limit and best-effort. The
target is not derived from the reservation arithmetic — it is a round number
asserted at compile time to exceed it
(`NOFILE_TARGET >= NOFILE_SHARE_PLANE_BUDGET + NOFILE_DAEMON_HEADROOM`, i.e.
16 shares × 8196 + 65536 headroom = 196672). The WARN no longer fires on
"could not reach the number": one fires if the raise itself errors, and a
second — the one that matters — if the resulting soft limit cannot admit even
ONE share without eating the daemon's headroom, in which case writable-`Bind`
sandboxes are refused.

Both are right. Together, the premise under D's number is gone: on any Linux host
that reaches the tier block, the soft limit the comment reasons from is 256×
larger than stated, so "leaves headroom under a 1024 soft limit" no longer
describes the process the constant runs in.

## Why this is a revisit and not a bug

Nothing is broken and nothing needs raising today — a bound that is more
conservative than its rationale is the safe direction, and the egress cap exists
to stop one sandbox's flood from starving the IPC accept loop, which it still
does. D's commit body named its own revisit trigger; that trigger has fired.

What to decide deliberately:

1. Whether 256 is still the number you want, given the real budget. The cap's
   *purpose* (fair share, not descriptor exhaustion) may well argue for keeping
   it exactly where it is — in which case the comment should say that instead.
2. Whether the comment should reference `NOFILE_TARGET` rather than a literal
   1024, so the two constants cannot drift apart silently again.
3. That the raise is Linux-and-tier-conditional: a host without the Firecracker
   tier keeps whatever soft limit it started with, so any coupling between the
   two numbers must not assume `NOFILE_TARGET`.

**Partially resolved (repo-correctness hardening, the review round).** The
comment no longer reasons from 1024: it now states that 256 is a FAIR-SHARE
bound rather than a descriptor-exhaustion one, which is why it deliberately
does NOT track `RLIMIT_NOFILE`, and records the conditionality from (3). That
closes the drift and answers (2) by rejecting the coupling rather than adopting
it. What stays open is (1) — whether 256 is the number you want — and that
needs a measurement, not an edit.

**Addendum (2026-09-28): the fair-share purpose has no per-sandbox mechanism.**
The constant's comment (`crates/proxenos-sandbox/src/egress/mod.rs:106`) calls
256 a FAIR-SHARE bound. But the semaphore is daemon-wide (`:117`), and ordinary
egress has no per-sandbox cap. One sandbox can therefore hold all 256 permits
for as long as its connections stay open, and starve every other sandbox's
egress. The only per-sandbox cap planned in the egress path is the stream cap
on gortyn/phase-5's `.mesh` branch.

The cheap shape is a per-sandbox sub-semaphore, taken before the global permit
and sized to a fraction of the total (for example 64). A refusal at the
per-sandbox bound appends a reason string, not a kind. It needs:

- a test for each ordering: a saturated sandbox against a quiet one;
- a discrimination proof that removing the sub-semaphore lets the saturated
  sandbox starve the quiet one.

This is the same measurement question as (1), scoped per sandbox. It was
surfaced by the same 2026-09-28 security review as `future/0158` and
`future/0159`.
